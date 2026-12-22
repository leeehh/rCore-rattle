//! Sv39 and user-transfer witnesses on the same Rust functions as the board.
use crate::hal::walk::{PhysMem, UserBytes};
use crate::kernel::mm::walk;
use std::cell::Cell;

struct Tree {
    root: u64,
    middle: u64,
    leaf: [u64; 3],
}

impl Tree {
    fn new() -> Self {
        // Consecutive VPNs 0, 1, and 2 map to 8, 20, and 12 respectively.
        Self {
            root: (2 << 10) | 1,
            middle: (3 << 10) | 1,
            leaf: [0x2017, 0x5017, 0x3017],
        }
    }
}

impl PhysMem for Tree {
    fn read_pte(&self, page: u64, index: u64) -> u64 {
        assert!(index < 512);
        match (page, index) {
            (1, 0) => self.root,
            (2, 0) => self.middle,
            (3, 0..=2) => self.leaf[index as usize],
            (1..=3, _) => 0,
            _ => panic!("unreachable page table {page}"),
        }
    }
}

const US: u64 = 0x0102_0304_0506 * 1_000_000 + 0x0b0c0d;

struct Ram {
    bytes: Vec<u8>,
    samples: Cell<usize>,
}

impl Ram {
    fn new() -> Self {
        Self {
            bytes: vec![0xab; 21 * 4096],
            samples: Cell::new(0),
        }
    }
}

impl UserBytes for Ram {
    fn read_user_byte(&self, pa: u64) -> u8 {
        self.bytes[pa as usize]
    }

    fn write_user_byte(&mut self, pa: u64, value: u8) {
        self.bytes[pa as usize] = value;
    }

    fn sample_us(&self) -> u64 {
        self.samples.set(self.samples.get() + 1);
        US
    }

    fn copy_le(&mut self, dst: u64, off: u64, len: u64, sec: u64, usec: u64) {
        assert!(len > 0 && dst % 4096 + len <= 4096);
        let packet = [sec.to_le_bytes(), usec.to_le_bytes()].concat();
        self.bytes[dst as usize..(dst + len) as usize]
            .copy_from_slice(&packet[off as usize..(off + len) as usize]);
    }
}

#[test]
fn address_boundaries() {
    for va in [
        0,
        4095,
        4096,
        0x0032_1456_789a,
        (1 << 38) - 1,
        1 << 38,
        (1 << 39) - 1,
        1 << 39,
        0xffff_ffbf_ffff_ffff,
        0xffff_ffc0_0000_0000,
        0xffff_ffff_ffff_e000,
        u64::MAX,
    ] {
        let signed = (((va << 25) as i64) >> 25) as u64;
        assert_eq!(walk::canonical(va), va == signed);
        assert_eq!(walk::extend(va), signed);
        let (a, b, c) = walk::indices(va);
        assert!(a < 512 && b < 512 && c < 512);
        let raw = (a << 30) | (b << 21) | (c << 12) | (va & 4095);
        assert_eq!(walk::extend(raw), signed);
        assert_eq!(walk::ceil(va), va.div_ceil(4096));
    }
}

#[test]
fn all_leaf_flags() {
    let mut table = Tree::new();
    for flags in 0u64..=255 {
        let pte = (8 << 10) | flags;
        table.leaf[0] = pte;
        for need in [2u8, 4, 8] {
            let allowed = flags & 1 != 0 && flags & 16 != 0 && flags & (need as u64) != 0;
            let malformed = flags & 4 != 0 && flags & 2 == 0;
            let translated = walk::translate_user(&table, 1, 4095, need);
            assert_eq!(translated, (allowed, if allowed { 0x8fff } else { 0 }));
            assert_eq!(walk::hw_leaf(pte, need), allowed && !malformed);
            assert!(!walk::hw_leaf(pte | (1 << 54), need));
        }
    }
    table.leaf[0] = 0;
    assert_eq!(walk::lookup(&table, 1, 0), (true, 0));
    table.middle = 0;
    assert_eq!(walk::lookup(&table, 1, 0), (false, 0));
    table.root = 0;
    assert_eq!(walk::lookup(&table, 1, 0), (false, 0));
}

#[test]
fn write_preflight() {
    let mut table = Tree::new();
    assert!(walk::readable(&table, 1, 4095, 4098));
    table.leaf[1] &= !2;
    assert!(!walk::readable(&table, 1, 4095, 4098));
    assert!(walk::readable(&table, 1, 4095, 1));
    assert!(!walk::readable(&table, 1, 4095, 2));
    assert!(walk::readable(&table, 1, u64::MAX, 0));
    assert!(!walk::readable(&table, 1, u64::MAX, 1));
    assert!(!walk::readable(&table, 1, 1 << 39, 1));
}

#[test]
fn every_time_split() {
    let mut table = Tree::new();
    let mut ram = Ram::new();
    let packet = [
        (US / 1_000_000).to_le_bytes(),
        (US % 1_000_000).to_le_bytes(),
    ]
    .concat();
    for n in 1..=16 {
        ram.bytes.fill(0xab);
        let mut expected = ram.bytes.clone();
        expected[0x9000 - n..0x9000].copy_from_slice(&packet[..n]);
        expected[0x14000..0x14000 + 16 - n].copy_from_slice(&packet[n..]);
        let va = (4096 - n) as u64;
        assert_eq!(walk::get_time(&table, &mut ram, 1, va), 0);
        assert!(ram.bytes == expected);
        assert_eq!(ram.samples.get(), n);
    }
    table.leaf[1] &= !4;
    let before = ram.bytes.clone();
    for va in [4090, 4095, 4096, 1 << 39, u64::MAX - 15] {
        assert_eq!(walk::get_time(&table, &mut ram, 1, va), u64::MAX);
        assert!(ram.bytes == before);
        assert_eq!(ram.samples.get(), 16);
    }
}

#[test]
fn byte_effects() {
    let mut table = Tree::new();
    let mut ram = Ram::new();
    assert_eq!(
        walk::access_byte(&table, &mut ram, 1, true, 4095, 0x1234),
        0
    );
    assert_eq!(walk::access_byte(&table, &mut ram, 1, false, 4095, 0), 0x34);
    assert_eq!(&ram.bytes[0x8ffe..=0x9000], &[0xab, 0x34, 0xab]);
    table.leaf[0] &= !4;
    assert_eq!(
        walk::access_byte(&table, &mut ram, 1, true, 4095, 0),
        u64::MAX
    );
    assert_eq!(ram.bytes[0x8fff], 0x34);
    table.leaf[0] &= !16;
    assert_eq!(
        walk::access_byte(&table, &mut ram, 1, false, 4095, 0),
        u64::MAX
    );
}

struct Sink(Vec<(u64, u64)>);
impl crate::hal::walk::Output for Sink {
    fn fragment(&mut self, pa: u64, n: u64) {
        assert!(n > 0 && pa % 4096 + n <= 4096);
        self.0.push((pa, n));
    }
}

#[test]
fn output_fragments() {
    let mut table = Tree::new();
    let mut out = Sink(Vec::new());
    assert!(!walk::write(&table, &mut out, 1, u64::MAX, 2));
    assert!(walk::write(&table, &mut out, 1, u64::MAX, 0));
    table.leaf[2] &= !16;
    assert!(!walk::write(&table, &mut out, 1, 4095, 4098));
    assert!(out.0.is_empty());
    table.leaf[2] |= 16;
    assert!(walk::write(&table, &mut out, 1, 4095, 4098));
    assert_eq!(out.0, [(0x8fff, 1), (0x14000, 4096), (0xc000, 1)]);
}

#[test]
fn cross_page_wait() {
    use crate::kernel::syscall::write_exit;
    let mut t = Tree::new();
    let mut ram = Ram::new();
    for n in 1..=4 {
        let addr = 4096 - n;
        let mut expected = ram.bytes.clone();
        t.leaf[1] = 0x5013;
        if n < 4 {
            assert!(!write_exit(&t, &mut ram, 1, addr, 0x12345678));
            assert_eq!(ram.bytes, expected);
        }
        t.leaf[1] = 0x5017;
        let status = 0xffff_ff17u32;
        assert!(write_exit(&t, &mut ram, 1, addr, status));
        for (i, b) in status.to_le_bytes().into_iter().enumerate() {
            let pa = walk::translate_user(&t, 1, addr + i as u64, 4);
            expected[pa.1 as usize] = b;
        }
        assert_eq!(ram.bytes, expected);
    }
    assert!(!write_exit(&t, &mut ram, 1, u64::MAX - 1, 7));
}

#[test]
fn retry_input() {
    use crate::kernel::fs::stdio::input;
    struct Event(u64);
    impl crate::hal::Input for Event {
        fn poll(&mut self) -> u64 {
            core::mem::replace(&mut self.0, u64::MAX)
        }
    }
    let mut t = Tree::new();
    let mut ram = Ram::new();
    assert_eq!(input(&t, &mut ram, 1, 0, &mut Event(u64::MAX)), 0);
    assert_eq!(ram.bytes[0x8000], 0xab);
    assert_eq!(input(&t, &mut ram, 1, 0, &mut Event(0)), 1);
    assert_eq!(ram.bytes[0x8000], 0);
    t.leaf[0] = 0x2013;
    let mut incoming = Event(0x41);
    assert_eq!(input(&t, &mut ram, 1, 0, &mut incoming), u64::MAX);
    assert_eq!(incoming.0, 0x41);
    assert_eq!(ram.bytes[0x8000], 0);
}

#[test]
fn user_path() {
    use crate::kernel::fs::open::path;

    struct Name<'a> {
        ram: &'a Ram,
        text: [u8; 27],
    }
    impl crate::hal::fs::Path for Name<'_> {
        fn load(&self, pa: u64) -> u8 {
            self.ram.read_user_byte(pa)
        }
        fn put(&mut self, index: u64, byte: u8) {
            self.text[index as usize] = byte;
        }
    }

    let mut table = Tree::new();
    let mut ram = Ram::new();
    let bytes = b"abcdefghijklmnopqrstuvwxyz7\0";
    // The NUL is itself a checked user read, even across a page boundary.
    for n in 1..=27 {
        ram.bytes[0x9000 - n..0x9000].copy_from_slice(&bytes[..n]);
        ram.bytes[0x14000..0x14000 + 28 - n].copy_from_slice(&bytes[n..]);
        let va = 4096 - n as u64;
        let mut name = Name {
            ram: &ram,
            text: [0; 27],
        };
        table.leaf[1] = 0x5013;
        assert_eq!(path(&table, &mut name, 1, va), 27);
        assert_eq!(&name.text, &bytes[..27]);
        table.leaf[1] = 0x5019;
        assert_eq!(path(&table, &mut name, 1, va), 0);
    }
    ram.bytes[0x8fff] = 0;
    let mut name = Name {
        ram: &ram,
        text: [0; 27],
    };
    assert_eq!(path(&table, &mut name, 1, 4094), 1);
    assert_eq!(path(&table, &mut name, 1, 4095), 0);
    assert_eq!(path(&table, &mut name, 1, 0), 0); // no terminator
    assert_eq!(path(&table, &mut name, 1, u64::MAX), 0);
}

#[test]
fn file_fragments() {
    use crate::kernel::fs::inode::transfer;
    let mut table = Tree::new();
    let mut out = Sink(Vec::new());
    // A file read must validate the full user destination even on short EOF.
    table.leaf[2] &= !4;
    assert_eq!(
        transfer(&table, &mut out, 1, 4095, 4098, false, 10, 7),
        (false, 0)
    );
    assert!(out.0.is_empty());
    // A write only needs readable pages. It is independent of the old EOF.
    assert_eq!(
        transfer(&table, &mut out, 1, 4095, 4098, true, 10, 7),
        (true, 4098)
    );
    assert_eq!(out.0, [(0x8fff, 1), (0x14000, 4096), (0xc000, 1)]);
    out.0.clear();
    table.leaf[2] = 0x3019;
    assert_eq!(
        transfer(&table, &mut out, 1, 4095, 4098, true, 10, 7),
        (false, 0)
    );
    assert!(out.0.is_empty());
    table.leaf[2] = 0x3017;
    assert_eq!(
        transfer(&table, &mut out, 1, 4095, 4098, false, 4, 7),
        (true, 0)
    );
    assert!(out.0.is_empty());
    assert_eq!(
        transfer(&table, &mut out, 1, 4095, 4098, false, 10, 7),
        (true, 3)
    );
    assert_eq!(out.0, [(0x8fff, 1), (0x14000, 2)]);
}

#[test]
fn stat_destination() {
    use crate::kernel::fs::stat::store;
    let mut table = Tree::new();
    for n in 1..=80 {
        let mut out = Sink(Vec::new());
        let va = 4096 - n;
        table.leaf[1] &= !4;
        if n < 80 {
            assert!(!store(&table, &mut out, 1, va));
            assert!(out.0.is_empty());
        }
        table.leaf[1] |= 4;
        assert!(store(&table, &mut out, 1, va));
        let mut expected = vec![(0x9000 - n, n)];
        if n < 80 {
            expected.push((0x14000, 80 - n));
        }
        assert_eq!(out.0, expected);
    }
    let mut out = Sink(Vec::new());
    assert!(!store(&table, &mut out, 1, u64::MAX - 78));
    assert!(out.0.is_empty());
}

impl crate::hal::argv::Source for Ram {
    fn load(&self, pa: u64) -> u8 {
        self.read_user_byte(pa)
    }
}

#[test]
fn signal_record() {
    use crate::kernel::{record, signal::Signals};
    let mut tree = Tree::new();
    let mut input = Ram::new();
    let mut out = Ram::new();
    let mut signals = Signals::new();
    let handler = 0x9876_5432_1020_3040u64;
    let mask = 0x3210_1234u32;
    // Two unaligned words cross a physical discontinuity. High padding on
    // input is ignored. Padding on output must not expose kernel memory.
    let mut data = [0xcc; 16];
    data[..8].copy_from_slice(&handler.to_le_bytes());
    data[8..12].copy_from_slice(&mask.to_le_bytes());
    input.bytes[0x8ffb..0x9000].copy_from_slice(&data[..5]);
    input.bytes[0x14000..0x1400b].copy_from_slice(&data[5..]);
    for (number, src, dst) in [
        (9, 4091, 8190),
        (19, 4091, 8190),
        (32, 4091, 8190),
        (10, 0, 8190),
        (10, 4091, 0),
        (10, u64::MAX - 8, 8190),
        (10, 12281, 8190),
        (10, 4091, 12281),
    ] {
        assert!(!record::exchange(
            &tree,
            &input,
            &mut out,
            &mut signals,
            1,
            number,
            src,
            dst
        ));
    }
    tree.leaf[2] &= !4;
    assert!(!record::exchange(
        &tree,
        &input,
        &mut out,
        &mut signals,
        1,
        10,
        4091,
        8190
    ));
    assert_eq!(signals.action(10), (0, 40));
    assert!(out.bytes.iter().all(|&x| x == 0xab));
    tree.leaf[2] |= 4;
    assert!(record::exchange(
        &tree,
        &input,
        &mut out,
        &mut signals,
        1,
        10,
        4091,
        8190
    ));
    assert_eq!(signals.action(10), (handler, mask));
    assert_eq!(&out.bytes[0x14ffe..0x15000], &[0; 2]);
    let mut expected = [0; 14];
    expected[6] = 40;
    assert_eq!(&out.bytes[0xc000..0xc00e], &expected);
    assert_eq!(out.bytes[0xc00e], 0xab);
}
