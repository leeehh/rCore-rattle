//! File descriptors, access modes and the RV64 stat ABI.
use crate::hal::fs::{CloneTable, Table};
use crate::kernel::fs::{fd, inode, open, stat, stdio};
use std::{cell::Cell, rc::Rc};

// Each open description owns a cursor. Fork copies the slots and shares
// the descriptions while closing and reusing slots remains local.
type Slot = Option<Rc<Cell<u64>>>;
#[derive(Default)]
struct Slots(Vec<Slot>);

impl Table for Slots {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn occupied(&self, index: u64) -> bool {
        self.0[index as usize].is_some()
    }
    fn install(&mut self, index: u64) {
        if index == self.len() {
            self.0.push(None);
        }
        assert!(self.0[index as usize]
            .replace(Rc::new(Cell::new(0)))
            .is_none());
    }
    fn remove(&mut self, index: u64) {
        assert!(self.0[index as usize].take().is_some());
    }
    fn clear(&mut self) {
        self.0.clear();
    }
}

struct Fork<'a> {
    parent: &'a Slots,
    child: Slots,
}

impl CloneTable for Fork<'_> {
    fn len(&self) -> u64 {
        self.parent.len()
    }
    fn append(&mut self, index: u64) {
        assert_eq!(index, self.child.len());
        self.child.0.push(self.parent.0[index as usize].clone());
    }
}

#[test]
fn descriptor_slots() {
    let mut parent = Slots::default();
    for i in 0..5 {
        assert_eq!(fd::publish(&mut parent), i);
    }
    for i in [3, 0] {
        assert!(fd::close(&mut parent, i));
        assert!(!fd::close(&mut parent, i));
    }
    for i in [5, u64::MAX] {
        assert!(!fd::close(&mut parent, i));
    }
    let mut fork = Fork {
        parent: &parent,
        child: Slots::default(),
    };
    fd::inherit(&mut fork);
    let mut child = fork.child;
    assert_eq!(child.len(), 5);
    for i in 0..5 {
        assert_eq!(child.occupied(i), i != 0 && i != 3);
    }
    let cursor = parent.0[4].as_ref().unwrap();
    let shared = child.0[4].as_ref().unwrap();
    shared.set(inode::advance(shared.get(), 17));
    assert_eq!(cursor.get(), 17);
    assert!(fd::close(&mut child, 4));
    for i in [0, 3, 4, 5] {
        assert_eq!(fd::publish(&mut child), i);
    }
    assert_eq!(child.0[4].as_ref().unwrap().get(), 0);
    assert_eq!(fd::first(&parent), 0);
    fd::release(&mut child);
    assert_eq!(child.len(), 0);
    assert_eq!(Rc::strong_count(cursor), 1);
    assert_eq!(cursor.get(), 17);
}

#[test]
fn open_flags() {
    // CREATE also clears an existing file. A nonzero flag word without
    // WRONLY selects read/write access, even if only TRUNC was requested.
    for (flags, missing, existing) in [(0, 0, 1), (0x200, 2, 3), (0x400, 0, 3), (0x600, 2, 3)] {
        for (exists, action) in [(true, existing), (false, missing)] {
            assert_eq!(open::intent(flags, exists), (action, true, flags != 0));
            assert_eq!(open::intent(flags | 1, exists), (action, false, true));
            assert_eq!(open::intent(flags | 2, exists), (action, true, true));
            assert_eq!(open::intent(flags | 3, exists), (action, false, true));
        }
    }
    for bit in 2..32 {
        if bit != 9 && bit != 10 {
            for exists in [false, true] {
                assert_eq!(open::intent(0x602 | (1 << bit), exists).0, 0);
            }
        }
    }
}

#[test]
fn file_extent() {
    let max = (28 + 128 + 128 * 128) * 512;
    for (size, offset, len, read) in [
        (0, 0, 1, 0),
        (3, 7, 5, 0), // another handle truncated the file
        (7, 7, 5, 0),
        (9, 7, 5, 2),
        (13, 7, 5, 5),
        (max, max - 1, 0, 0),
        (max, max - 1, u64::MAX, 1),
    ] {
        assert_eq!(inode::extent(false, size, offset, len), read);
        assert_eq!(inode::extent(true, size, offset, len), len);
        assert_eq!(inode::advance(offset, read), offset + read);
    }
    assert!(inode::allowed(false, true, false, max, u64::MAX));
    assert!(!inode::allowed(false, false, true, 0, 1));
    assert!(!inode::allowed(true, true, false, 0, 1));
    assert!(inode::allowed(true, false, true, max - 1, 1));
    assert!(inode::allowed(true, false, true, max, 0));
    for (offset, len) in [(max - 1, 2), (max + 1, 0), (1, u64::MAX), (u64::MAX, 1)] {
        assert!(!inode::allowed(true, true, true, offset, len));
    }
}

#[test]
fn stat_bytes() {
    let ino = 0xfedc_ba98_7654_3210u64;
    let mode = 0x1234_5678u32;
    let links = 0x90ab_cdefu32;
    let mut record = [0; 80];
    record[8..16].copy_from_slice(&ino.to_le_bytes());
    record[16..20].copy_from_slice(&mode.to_le_bytes());
    record[20..24].copy_from_slice(&links.to_le_bytes());
    for (i, byte) in record.into_iter().enumerate() {
        assert_eq!(stat::byte(ino, mode, links, i as u64), byte, "offset {i}");
    }
}

#[test]
fn stream_modes() {
    for len in [0, 1, 2, u64::MAX] {
        assert_eq!(stdio::accepts(true, false, len), len == 1);
        assert!(!stdio::accepts(true, true, len));
        assert!(!stdio::accepts(false, false, len));
        assert!(stdio::accepts(false, true, len));
    }
}
