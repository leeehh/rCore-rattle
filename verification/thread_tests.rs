use crate::hal::{sched::Ready, timer::Alarms};
use crate::kernel::{task, timer};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

struct Run(VecDeque<u64>, Option<u64>);
impl Ready for Run {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn take(&mut self, index: u64) {
        self.1 = self.0.remove(index as usize);
    }
}

#[test]
fn fifo() {
    let mut run = Run(VecDeque::from([42, 0, 29]), None);
    for id in [42, 0, 29] {
        assert!(task::fetch(&mut run));
        assert_eq!(run.1, Some(id));
    }
    assert!(!task::fetch(&mut run));
    assert_eq!(run.1, Some(29));
}

#[test]
fn lifetime() {
    for code in [0, 37, u32::MAX, u32::MAX - 1] {
        assert_eq!(task::wait(0, 0, true, true, code), (false, u32::MAX));
        assert_eq!(task::wait(0, 1, false, false, code), (false, u32::MAX));
        assert_eq!(task::wait(0, 1, true, false, code), (false, u32::MAX - 1));
        assert_eq!(task::wait(0, 1, true, true, code), (true, code));
    }
    let limit = 1 << 38;
    assert_eq!(task::stack(limit - 8192, 0), (true, limit - 8192));
    assert_eq!(task::stack(limit - 8191, 0), (false, 0));
    assert_eq!(task::stack(0, u64::MAX), (false, 0));
    assert_eq!(task::stack(0x1000, 1), (true, 0x4000));
    assert_eq!(task::TEST, 0x100000);
    assert_eq!(task::shutdown(0), 0x5555);
    assert_eq!(task::shutdown(u32::MAX), 0x13333);
}

struct Heap(BinaryHeap<Reverse<(u64, u64)>>, Vec<u64>);
impl Alarms for Heap {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn earliest(&self) -> u64 {
        self.0.peek().unwrap().0 .0
    }
    fn wake_first(&mut self) {
        self.1.push(self.0.pop().unwrap().0 .1);
    }
}

#[test]
fn alarms() {
    assert_eq!(timer::millis(12499), 0);
    assert_eq!(timer::millis(12500), 1);
    assert_eq!(timer::millis(u64::MAX), u64::MAX / 12500);
    let mut h = Heap(
        BinaryHeap::from([
            Reverse((30, 4)),
            Reverse((9, 1)),
            Reverse((10, 2)),
            Reverse((10, 3)),
            Reverse((10, 0)),
            Reverse((u64::MAX, 5)),
        ]),
        Vec::new(),
    );
    h.0.retain(|e| e.0 .1 != 0);
    timer::drain(&mut h, 10);
    assert_eq!(h.1, [1, 2, 3]);
    timer::drain(&mut h, 10);
    assert_eq!(h.1, [1, 2, 3]);
    timer::drain(&mut h, u64::MAX);
    assert_eq!(h.1, [1, 2, 3, 4, 5]);
}

#[test]
fn phases_and_entry() {
    let cx = crate::kernel::trap::thread(0x1110, 0x4000, 37, u64::MAX, 13, 0x8000, 64);
    assert_eq!(
        (cx.sepc, cx.sp, cx.a0, cx.sstatus & 0x100),
        (0x1110, 0x4000, 37, 0)
    );
    assert_eq!(
        (cx.kernel_satp, cx.kernel_sp, cx.trap_handler),
        (13, 0x8000, 64)
    );
    for blocked in [true, false] {
        let mut s = task::ready();
        assert!(!task::wake(&mut s));
        assert!(task::dispatch(&mut s));
        assert_eq!(s.phase, task::RUNNING);
        assert!(!task::dispatch(&mut s));
        assert!(!task::wake(&mut s));
        assert_eq!(task::suspend(&mut s, blocked), !blocked);
        if blocked {
            assert!(!task::dispatch(&mut s));
        }
        assert_eq!(task::wake(&mut s), blocked);
        assert!(!task::wake(&mut s));
        assert!(task::dispatch(&mut s));
        task::retire(&mut s);
        assert!(!task::wake(&mut s));
        assert!(!task::dispatch(&mut s));
    }
}
