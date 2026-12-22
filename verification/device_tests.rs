//! Exercise the same entry points used by the legacy VirtIO driver.
use crate::hal::block::Queue;
use crate::kernel::block::{advance, completed, descriptor, direct, transfer, valid_arena, MMIO};

#[test]
fn pinned_layout() {
    let base = 0x8800_0000 - 12288;
    assert!(valid_arena(base));
    for bad in [base - 1, base + 4096, MMIO, 0x8000_0000, u64::MAX] {
        assert!(!valid_arena(bad));
    }
    let slot = MMIO / 4096;
    assert!(direct((slot << 10) | 0xc7, slot));
    assert!(!direct((slot << 10) | 0xd7, slot));
    assert!(!direct((slot << 10) | 0xcf, slot));
    assert!(!direct((slot << 10) | 7, slot + 1));
    for flags in [1, 3] {
        assert_eq!(descriptor(base, 0, flags), (base + 8192, 16, 1, 1));
        assert_eq!(descriptor(base, 1, flags), (base + 8704, 512, flags, 2));
        assert_eq!(descriptor(base, 2, flags), (base + 8208, 1, 2, 0));
    }
}

#[test]
fn completion_ticket() {
    for cursor in 0..=u16::MAX {
        let used = cursor.wrapping_add(1);
        assert_eq!(advance(cursor), (cursor % 16, used));
        assert!(completed(cursor, used, 0, 0));
        assert!(!completed(cursor, cursor, 0, 0));
        assert!(!completed(cursor, used, 1, 0));
        assert!(!completed(cursor, used, 0, 1));
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Device {
    blocks: [[u8; 512]; 3],
    host: [u8; 512],
    dma: [u8; 512],
    pending: Option<(usize, bool)>,
    done: bool,
}

impl Queue for Device {
    fn inspect(&self) -> (u64, bool) {
        (3, self.pending.is_none())
    }
    fn submit(&mut self, sector: u64, writing: bool, flags: u16) {
        assert!(self.pending.is_none());
        assert_eq!(flags, if writing { 1 } else { 3 });
        self.pending = Some((sector as usize, writing));
        if writing {
            self.dma = self.host;
        }
    }
    fn wait(&mut self) {
        let (i, writing) = self.pending.unwrap();
        assert!(!self.done);
        if writing {
            self.blocks[i] = self.dma;
        } else {
            self.dma = self.blocks[i];
        }
        self.done = true;
    }
    fn consume(&mut self) {
        assert!(self.done);
        if !self.pending.take().unwrap().1 {
            self.host = self.dma;
        }
        self.done = false;
    }
}

#[test]
fn read_write() {
    let mut dev = Device {
        blocks: [[0xaa; 512], [0xbb; 512], [0xcc; 512]],
        host: std::array::from_fn(|i| i as u8),
        dma: [0; 512],
        pending: None,
        done: false,
    };
    let before = dev.clone();
    for (s, n) in [(3, 512), (0, 511), (0, 513), (u64::MAX, 512)] {
        assert!(!transfer(&mut dev, s, n, true));
        assert_eq!(dev, before);
    }
    dev.submit(0, false, 3);
    let busy = dev.clone();
    assert!(!transfer(&mut dev, 1, 512, true));
    assert_eq!(dev, busy);
    dev.wait();
    dev.consume();
    dev.host = before.host;
    assert!(transfer(&mut dev, 1, 512, true));
    assert_eq!(dev.blocks, [[0xaa; 512], before.host, [0xcc; 512]]);
    dev.host = [0; 512];
    assert!(transfer(&mut dev, 1, 512, false));
    assert_eq!(dev.host, before.host);
    assert!(dev.pending.is_none());
}
