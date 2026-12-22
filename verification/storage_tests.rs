//! Shared storage policy tests, independent of the disk and VirtIO driver.
use crate::verified::{bitmap, cache, inode, layout};
use std::collections::BTreeSet;

struct Map(Vec<bool>);
impl bitmap::Bits for Map {
    fn test(&self, bit: u64) -> bool {
        self.0[bit as usize]
    }
    fn store(&mut self, bit: u64, value: bool) {
        let cell = &mut self.0[bit as usize];
        assert_ne!(*cell, value);
        *cell = value;
    }
}
#[test]
fn bitmap_capacity() {
    let mut disk = Map(vec![true; 32768]);
    disk.0[31734..].fill(false);
    for p in [0, 63, 64, 4095, 4096, 31733] {
        disk.0[p] = false;
    }
    for p in [0, 63, 64, 4095, 4096, 31733] {
        assert_eq!(bitmap::allocate(&mut disk, 31734), p);
        assert!(disk.0[p as usize]);
        let (sector, word, bit) = bitmap::split(p);
        assert_eq!(p, sector * 4096 + word * 64 + bit);
    }
    assert_eq!(bitmap::allocate(&mut disk, 31734), 31734);
    assert!(!bitmap::release(&mut disk, 31734, 31734));
    assert!(bitmap::release(&mut disk, 31734, 63));
    assert!(!bitmap::release(&mut disk, 31734, 63));
    assert_eq!(bitmap::allocate(&mut disk, 31734), 63);
    assert!(disk.0[31734..].iter().all(|b| !b));
}
#[test]
fn volume_tail() {
    assert_eq!(layout::geometry(32768, 1), (1024, 8, 31734));
    assert_eq!(layout::geometry(5123, 1), (1024, 1, 4096));
    assert_eq!(layout::geometry(5124, 1), (1024, 2, 4096));
    assert_eq!(layout::sector(1034, 31734, 31733), (true, 32767));
    assert_eq!(layout::sector(1034, 31734, 31734), (false, 0));
    assert_eq!(layout::relative(1034, 31734, 1033), (false, 0));
    for id in 0..31734 {
        let (valid, physical) = layout::sector(1034, 31734, id);
        assert!(valid);
        assert_eq!(layout::relative(1034, 31734, physical), (true, id));
    }
    for inode in 0..4096 {
        let (block, offset) = layout::position(2, inode);
        assert_eq!(layout::identify(2, block, offset), inode);
    }
}

struct Cache([bool; 16]);
impl cache::Slots for Cache {
    fn entry(&self, index: u64) -> (u64, bool) {
        (index + 1, self.0[index as usize])
    }
}

#[test]
fn cache_priority() {
    let mut queue = Cache([true; 16]);
    assert_eq!(cache::select(&queue, 16, 0), (3, 16));
    queue.0[4] = false;
    queue.0[5] = false;
    assert_eq!(cache::select(&queue, 16, 16), (0, 15));
    assert_eq!(cache::select(&queue, 15, 16), (1, 15));
    assert_eq!(cache::select(&queue, 16, 17), (2, 4));
    assert_eq!(cache::select(&queue, 0, 1), (1, 0));
}

struct Line {
    dirty: bool,
    disk: u8,
    cache: u8,
    writes: u32,
}
impl cache::Line for Line {
    fn modified(&self) -> bool {
        self.dirty
    }
    fn write_back(&mut self) {
        assert!(self.dirty);
        self.disk = self.cache;
        self.writes += 1;
    }
    fn clean(&mut self) {
        assert_eq!(self.disk, self.cache);
        self.dirty = false;
    }
}

#[test]
fn cache_sync() {
    let mut line = Line {
        dirty: true,
        disk: 1,
        cache: 6,
        writes: 0,
    };
    cache::sync(&mut line);
    cache::sync(&mut line);
    assert_eq!((line.dirty, line.disk, line.writes), (false, 6, 1));
}

#[test]
fn tree_slots() {
    assert_eq!(layout::sectors(0), 0);
    assert_eq!(layout::sectors(513), 2);
    assert_eq!(layout::sectors(8467968), 16539);
    assert_eq!(layout::physical(284), 288);
    assert_eq!(layout::physical(16539), 16669);
    let mut seen = BTreeSet::new();
    for rank in 0..16669 {
        let slot = layout::slot(rank);
        assert!(seen.insert(slot));
        assert!(match slot {
            (0, 0, i) => i < 29,
            (1 | 2, 0, i) => i < 128,
            (3, row, i) => row < 128 && i < 128,
            _ => false,
        });
    }
    for i in 0..16539 {
        let leaf = layout::leaf(i);
        assert_eq!(layout::slot(layout::physical(i + 1) - 1), leaf);
    }
}

#[derive(Default)]
struct Tree(Vec<(u8, u64, u64)>);
impl inode::Tree for Tree {
    fn visit(&mut self, slot: (u8, u64, u64)) {
        self.0.push(slot);
    }
}

#[test]
fn suffix() {
    let mut growth = Tree::default();
    for (a, b) in [
        (0, 27),
        (27, 28),
        (28, 155),
        (155, 156),
        (156, 283),
        (283, 284),
    ] {
        inode::visit(&mut growth, a, b);
        assert_eq!(growth.0.len(), layout::physical(b) as usize);
    }
    let mut clear = Tree::default();
    inode::visit(&mut clear, 0, 284);
    assert_eq!(growth.0, clear.0);
    assert_eq!(clear.0[27], (0, 0, 27));
    assert_eq!(clear.0[156], (0, 0, 28));
    assert_eq!(clear.0[286], (2, 0, 1));
    assert_eq!(clear.0[287], (3, 1, 0));
}

#[derive(Default)]
struct Io(Vec<(u64, u64, u64, u64)>);
impl inode::Transfer for Io {
    fn fragment(&mut self, block: u64, offset: u64, pos: u64, len: u64) {
        self.0.push((block, offset, pos, len));
    }
}
#[test]
fn sector_transfer() {
    let mut io = Io::default();
    assert_eq!(inode::transfer(&mut io, 0, 0, u64::MAX), 0);
    assert_eq!(inode::transfer(&mut io, 40, 512, 20), 0);
    assert_eq!(inode::transfer(&mut io, 1025, 511, u64::MAX), 514);
    assert_eq!(io.0, [(0, 511, 0, 1), (1, 0, 1, 512), (2, 0, 513, 1)]);
}
