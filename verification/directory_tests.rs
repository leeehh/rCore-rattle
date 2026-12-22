use crate::verified::directory::{scan, valid, Name, Slots};
use crate::verified::vfs::{add, end, live, remove, Addition, Removal};

// Record each effect so early returns, double releases and reorderings
// can also be checked at the concrete u32/u64 boundaries.
#[derive(Default)]
struct Audit(Vec<(&'static str, u64)>);
impl Addition for Audit {
    fn initialize(&mut self) -> u32 {
        self.0.push(("allocate", 4));
        4
    }
    fn insert(&mut self, index: u64, id: u32) {
        assert_eq!(id, 4);
        self.0.push(("insert", index));
    }
    fn increment(&mut self, id: u32, count: u32) {
        assert_eq!(id, 4);
        self.0.push(("increment", count as u64));
    }
    fn sync(&mut self) {
        self.0.push(("sync", 0));
    }
}
impl Removal for Audit {
    fn erase(&mut self, index: u64) {
        self.0.push(("erase", index));
    }
    fn decrement(&mut self, id: u32, count: u32) {
        assert_eq!(id, 4);
        self.0.push(("decrement", count as u64));
    }
    fn retire(&mut self, id: u32, next: u64) {
        assert_eq!(id, 4);
        self.0.push(("retire", next));
    }
    fn clear(&mut self, id: u32) {
        self.0.push(("clear", id as u64));
    }
    fn free(&mut self, id: u32) {
        self.0.push(("free", id as u64));
    }
    fn sync(&mut self) {
        self.0.push(("sync", 0));
    }
}

#[test]
fn publish_link() {
    let mut tx = Audit::default();
    assert_eq!(add(&mut tx, false, false, 5, 4, u32::MAX), 0);
    assert_eq!(add(&mut tx, false, false, 5, 0, 0), 0);
    assert_eq!(add(&mut tx, true, true, 5, 0, 0), 0);
    assert!(tx.0.is_empty());
    assert_eq!(add(&mut tx, true, false, 5, 0, 0), 4);
    assert_eq!(tx.0, [("allocate", 4), ("insert", 5), ("sync", 0)]);
    tx.0.clear();
    assert_eq!(add(&mut tx, false, false, 3, 4, 1), 4);
    assert_eq!(tx.0, [("insert", 3), ("increment", 2), ("sync", 0)]);
}

#[test]
fn retire_before_reuse() {
    let mut tx = Audit::default();
    assert!(!remove(&mut tx, 5, 4, 1, u64::MAX));
    assert!(!remove(&mut tx, 5, 0, 0, 0));
    assert!(tx.0.is_empty());
    assert!(remove(&mut tx, 5, 4, 2, u64::MAX));
    assert_eq!(tx.0, [("erase", 5), ("decrement", 1), ("sync", 0)]);
    tx.0.clear();
    assert!(remove(&mut tx, 3, 4, 1, 9));
    assert_eq!(
        tx.0,
        [
            ("erase", 3),
            ("decrement", 0),
            ("retire", 10),
            ("clear", 4),
            ("free", 4),
            ("sync", 0)
        ]
    );
}

impl Name for &str {
    fn length(&self) -> u64 {
        self.len() as u64
    }
    fn byte(&self, index: u64) -> u8 {
        self.as_bytes()[index as usize]
    }
}

impl Slots for &[(u32, bool)] {
    fn length(&self) -> u64 {
        self.len() as u64
    }
    fn entry(&self, index: u64) -> (u32, bool) {
        self[index as usize]
    }
}

#[test]
fn component_and_vacancy() {
    for name in ["", ".", "..", "a/b", "a\0b", "文件文件文件文件文件"] {
        assert!(!valid(&name));
    }
    for name in ["a", "...", ".a", "文件文件文件文件名"] {
        assert!(valid(&name));
    }
    // Even if the old bytes still match, slot 1 has no live name.
    let rows: &[(u32, bool)] = &[(7, false), (0, true), (8, true), (9, true)];
    assert_eq!(scan(&rows, true), (1, 0));
    assert_eq!(scan(&rows, false), (2, 8));
    assert_eq!(scan(&&rows[..2], false), (2, 0));
    assert_eq!(scan(&&rows[2..], true), (2, 0));
}

#[test]
fn generation_and_file_limit() {
    const MAX: u64 = 16_540 * 512;
    assert!(live(u64::MAX, u64::MAX));
    assert!(!live(u64::MAX - 1, u64::MAX));
    assert_eq!(end(MAX - 1, 1), (true, MAX));
    for (offset, count) in [
        (100, 0),
        (MAX, 1),
        (0, MAX + 1),
        (u64::MAX, 1),
        (1, u64::MAX),
    ] {
        assert_eq!(end(offset, count), (false, 0));
    }
}
