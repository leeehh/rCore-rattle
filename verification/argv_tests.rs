//! Old virtual addresses and new stack offsets deliberately occupy
//! different ranges. Each adjacent user page maps to an unrelated frame.
use crate::hal::{
    argv::{Source, Stack},
    walk::PhysMem,
};
use crate::kernel::argv;

const TOP: u64 = 0xc000;
const BASE: u64 = TOP - 8192;
const FRAMES: [usize; 4] = [5, 17, 7, 11];

struct Memory {
    ram: Vec<u8>,
    flags: [u64; 4],
}

impl Memory {
    fn new() -> Self {
        Self {
            ram: vec![0xff; 18 * 4096],
            flags: [0x13; 4],
        }
    }

    fn write(&mut self, addr: u64, data: &[u8]) {
        for (i, &byte) in data.iter().enumerate() {
            let va = addr as usize + i;
            self.ram[FRAMES[va / 4096] * 4096 + va % 4096] = byte;
        }
    }

    fn vector(&mut self, addr: u64, slots: &[u64]) {
        for (i, slot) in slots.iter().enumerate() {
            self.write(addr + i as u64 * 8, &slot.to_le_bytes());
        }
    }
}

impl PhysMem for Memory {
    fn read_pte(&self, page: u64, index: u64) -> u64 {
        match (page, index) {
            (1, 0) => (2 << 10) | 1,
            (2, 0) => (3 << 10) | 1,
            (3, 0..=3) => ((FRAMES[index as usize] as u64) << 10) | self.flags[index as usize],
            _ => 0,
        }
    }
}

impl Source for Memory {
    fn load(&self, pa: u64) -> u8 {
        let page = FRAMES
            .iter()
            .position(|&p| p == pa as usize / 4096)
            .unwrap();
        assert_eq!(self.flags[page] & 0x13, 0x13);
        self.ram[pa as usize]
    }
}

struct Image([u8; 8192]);

impl Stack for Image {
    fn put(&mut self, offset: u64, value: u8) {
        self.0[offset as usize] = value;
    }

    fn pointer(&mut self, offset: u64, value: u64) {
        assert_eq!(offset % 8, 0);
        let start = offset as usize;
        self.0[start..start + 8].copy_from_slice(&value.to_le_bytes());
    }
}

impl Image {
    fn slot(&self, address: u64) -> u64 {
        let start = (address - BASE) as usize;
        u64::from_le_bytes(self.0[start..start + 8].try_into().unwrap())
    }
}

#[test]
fn split_words() {
    let mut mem = Memory::new();
    let value = 0xfedc_ba98_7654_3210;
    for addr in 4088..=4096 {
        mem.vector(addr, &[value]);
        assert_eq!(argv::word(&mem, &mem, 1, addr), (true, value));
        for denied in [0, 0x03, 0x11] {
            mem.flags[1] = denied;
            assert_eq!(argv::word(&mem, &mem, 1, addr).0, addr == 4088);
        }
        mem.flags[1] = 0x13;
    }
    for addr in [u64::MAX - 7, u64::MAX, 1 << 38, 16377] {
        assert_eq!(argv::word(&mem, &mem, 1, addr), (false, 0));
    }
}

#[test]
fn pack_strings() {
    let mut mem = Memory::new();
    let mut image = Image([0xaa; 8192]);
    let vector = 4093;
    mem.vector(vector, &[8189, 71, 9000, 0]);
    mem.write(8189, b"rv64_image\0");
    mem.write(71, b"\0");
    let mut large = vec![0x6f; 4111];
    large.push(0);
    mem.write(9000, &large);
    // The vector, first argument and staged last argument each cross a page.
    let (ok, argc, table, sp) = argv::pack(&mem, &mem, &mut image, 1, vector, TOP);
    assert!(ok);
    assert_eq!((argc, table, sp % 8), (3, TOP - 32, 0));
    assert_eq!(image.slot(TOP - 8), 0);
    let mut cursor = table;
    for (index, expected) in [b"rv64_image\0".as_slice(), b"\0", &large]
        .into_iter()
        .enumerate()
    {
        cursor -= expected.len() as u64;
        assert_eq!(image.slot(table + index as u64 * 8), cursor);
        let offset = (cursor - BASE) as usize;
        assert_eq!(&image.0[offset..offset + expected.len()], expected);
    }
    assert_eq!(sp, cursor & !7);
    assert!(image.0[..(cursor - BASE) as usize]
        .iter()
        .all(|&b| b == 0xaa));
}

#[test]
fn vector_limits() {
    let mut mem = Memory::new();
    let mut image = Image([0xaa; 8192]);
    mem.vector(48, &[0]);
    assert_eq!(
        argv::pack(&mem, &mem, &mut image, 1, 48, TOP),
        (true, 0, TOP - 8, TOP - 8)
    );
    assert_eq!(image.slot(TOP - 8), 0);
    for vector in [0, 4094, 16380, u64::MAX] {
        assert!(!argv::pack(&mem, &mem, &mut image, 1, vector, TOP).0);
    }
    for top in [4096, 8193, u64::MAX] {
        assert!(!argv::pack(&mem, &mem, &mut image, 1, 48, top).0);
    }
    // No null pointer within 1024 slots, then no NUL within the remaining stack.
    mem.vector(128, &[91; 1024]);
    assert!(!argv::pack(&mem, &mem, &mut image, 1, 128, TOP).0);
    mem.vector(128, &[9000, 0]);
    assert!(!argv::pack(&mem, &mem, &mut image, 1, 128, TOP).0);
    mem.vector(128, &[1024, 0]);
    mem.write(1024, &[1; 8176]);
    mem.write(1024 + 8176, &[0]);
    assert!(!argv::pack(&mem, &mem, &mut image, 1, 128, TOP).0);
    mem.write(1024 + 8175, &[0]);
    assert_eq!(
        argv::pack(&mem, &mem, &mut image, 1, 128, TOP),
        (true, 1, TOP - 16, BASE)
    );
    assert_eq!(image.slot(TOP - 16), BASE);
    mem.flags[1] = 0x03;
    assert!(!argv::pack(&mem, &mem, &mut image, 1, 128, TOP).0);
}
