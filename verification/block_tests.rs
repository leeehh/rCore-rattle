use crate::hal::block::{Request, Used};
use crate::kernel::block;
use std::collections::VecDeque;

#[derive(Default)]
struct Queue {
    entries: VecDeque<u16>,
    wake: Vec<u16>,
}

impl Used for Queue {
    fn pop(&mut self) -> (bool, u16) {
        self.entries.pop_front().map_or((false, 0), |t| (true, t))
    }
    fn signal(&mut self, token: u16) {
        self.wake.push(token);
    }
}

#[test]
fn used_ring() {
    let mut q = Queue::default();
    assert!(!block::service(&mut q));
    assert!(q.wake.is_empty());
    q.entries.extend([12, 3, 0, 9]);
    while block::service(&mut q) {}
    assert_eq!(q.wake, [12, 3, 0, 9]);
    q.entries.push_back(3);
    assert!(block::service(&mut q));
    assert!(!block::service(&mut q));
    assert_eq!(q.wake, [12, 3, 0, 9, 3]);
}

struct Command {
    queue: Queue,
    phase: u8,
    token: u16,
    early: bool,
    ok: bool,
}

impl Request for Command {
    fn synchronous(&mut self) -> bool {
        assert_eq!(self.phase, 0);
        self.phase = 5;
        self.ok
    }
    fn submit(&mut self) -> u16 {
        assert_eq!(self.phase, 0);
        self.phase = 1;
        // DMA may finish even when interrupts are masked.
        if self.early {
            self.queue.entries.push_back(self.token);
        }
        self.token
    }
    fn block_on(&mut self, token: u16) {
        assert_eq!((self.phase, token), (1, self.token));
        self.phase = 2;
    }
    fn unlock(&mut self) {
        assert_eq!(self.phase, 2);
        self.phase = 3;
        if self.early {
            assert!(block::service(&mut self.queue));
        }
    }
    fn switch(&mut self) {
        assert_eq!(self.phase, 3);
        if !self.early {
            self.queue.entries.push_back(self.token);
            assert!(block::service(&mut self.queue));
        }
        assert_eq!(self.queue.wake, [self.token]);
        self.phase = 4;
    }
    fn successful(&self) -> bool {
        assert_eq!(self.phase, 4);
        self.ok
    }
}

#[test]
fn request_lifetime() {
    for token in [0, 3, 6, 9, 12] {
        for ok in [true, false] {
            for early in [true, false] {
                for asynchronous in [true, false] {
                    let mut cmd = Command {
                        queue: Queue::default(),
                        token,
                        ok,
                        early,
                        phase: 0,
                    };
                    assert_eq!(block::transfer(&mut cmd, asynchronous), ok);
                    assert_eq!(cmd.phase, if asynchronous { 4 } else { 5 });
                    assert_eq!(cmd.queue.wake.len(), usize::from(asynchronous));
                }
            }
        }
    }
}

#[test]
fn pinned_command_layout() {
    let mut previous = 0;
    for slot in 0..5 {
        let (head, offset) = block::chain(slot);
        assert_eq!(block::slot(u32::from(head)), (true, u32::from(slot)));
        assert!(head + 2 < 16);
        assert!(previous <= offset && offset + 16 <= 4096);
        previous = offset + 16;
        let header = 0x8020_0000 + u64::from(offset);
        for writing in [true, false] {
            let descriptor =
                |i| block::descriptor(head, i, header, 0x8100_0000, 0x8110_0000, writing);
            assert_eq!(descriptor(0), (header, 16, 1, head + 1));
            assert_eq!(
                descriptor(1),
                (0x8100_0000, 512, if writing { 1 } else { 3 }, head + 2)
            );
            assert_eq!(descriptor(2), (0x8110_0000, 1, 2, 0));
        }
    }
    for invalid in [1, 5, 13, 14, 15, 16, 65536, u32::MAX] {
        assert!(!block::slot(invalid).0);
    }
}

#[test]
fn wrapping_ring_index() {
    for i in 0..=u16::MAX {
        assert_eq!(block::advance(i), (i % 16, i.wrapping_add(1)));
    }
}
