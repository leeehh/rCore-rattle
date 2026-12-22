use core::cmp::Ordering;

use crate::platform::device_tree::clock_freq;
use crate::hal::timer::Alarms;
use crate::kernel::timer;
use crate::platform::sbi::set_timer;
use crate::platform::sync::UPIntrFreeCell;
use crate::platform::task::{TaskControlBlock, wakeup_task};
use alloc::collections::BinaryHeap;
use alloc::sync::Arc;
use lazy_static::*;
use riscv::register::time;

pub fn get_time() -> usize {
    time::read()
}

pub fn get_time_ms() -> usize {
    timer::millis(get_time() as u64, clock_freq() as u64) as usize
}

pub fn set_next_trigger() {
    set_timer(timer::deadline(get_time() as u64, clock_freq() as u64) as usize);
}

pub struct TimerCondVar {
    pub expire_ms: usize,
    pub task: Arc<TaskControlBlock>,
}

impl PartialEq for TimerCondVar {
    fn eq(&self, other: &Self) -> bool {
        self.expire_ms == other.expire_ms
    }
}
impl Eq for TimerCondVar {}
impl PartialOrd for TimerCondVar {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TimerCondVar {
    fn cmp(&self, other: &Self) -> Ordering {
        // BinaryHeap is a max-heap. Reverse the full unsigned deadline order.
        other.expire_ms.cmp(&self.expire_ms)
    }
}

lazy_static! {
    static ref TIMERS: UPIntrFreeCell<BinaryHeap<TimerCondVar>> =
        unsafe { UPIntrFreeCell::new(BinaryHeap::<TimerCondVar>::new()) };
}

pub fn add_timer(expire_ms: usize, task: Arc<TaskControlBlock>) {
    let mut timers = TIMERS.exclusive_access();
    timers.push(TimerCondVar { expire_ms, task });
}

impl Alarms for BinaryHeap<TimerCondVar> {
    fn len(&self) -> u64 {
        BinaryHeap::len(self) as u64
    }

    fn earliest(&self) -> u64 {
        self.peek().unwrap().expire_ms as u64
    }

    fn wake_first(&mut self) {
        wakeup_task(Arc::clone(&self.peek().unwrap().task));
        self.pop();
    }
}

pub fn check_timer() {
    let now = get_time_ms() as u64;
    TIMERS.exclusive_session(|timers| timer::drain(timers, now));
}
