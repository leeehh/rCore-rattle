//! Use the reference chapter’s timer period.
use super::sbi;
use riscv::register::{sie, time};

pub(crate) struct Timer;

pub(super) fn now() -> u64 {
    time::read() as u64
}

impl crate::hal::timer::Clock for Timer {
    fn enable(&mut self) {
        // SAFETY: the trap vector is installed; SIE stays masked in the kernel.
        unsafe { sie::set_stimer() };
    }

    fn interval(&self) -> u64 {
        crate::hal::timer::slice_ticks()
    }

    fn sample(&self) -> u64 {
        now()
    }

    fn set(&mut self, at: u64) {
        sbi::set_timer(at);
    }
}

use crate::platform::config::CLOCK_FREQ;

/// The number of microseconds per second
#[allow(dead_code)]
const MICRO_PER_SEC: usize = 1_000_000;

/// Get the current time in ticks
pub fn get_time() -> usize {
    time::read()
}

/// get current time in milliseconds
#[allow(dead_code)]
pub fn get_time_ms() -> usize {
    crate::kernel::timer::millis(now()) as usize
}

/// get current time in microseconds
#[allow(dead_code)]
pub fn get_time_us() -> usize {
    (time::read() as u128 * MICRO_PER_SEC as u128 / CLOCK_FREQ as u128) as usize
}

/// Set the next timer interrupt
pub fn set_next_trigger() {
    crate::kernel::timer::program(&mut crate::platform::timer::Timer);
}

use super::sync::UPSafeCell;
use super::task::{wakeup_task, TaskControlBlock};
use alloc::{collections::BinaryHeap, sync::Arc};
use core::cmp::Ordering;
use lazy_static::*;
/// condvar for timer
pub struct TimerCondVar {
    /// The time when the timer expires, in milliseconds
    pub expire_ms: usize,
    /// The task to be woken up when the timer expires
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
        other.expire_ms.cmp(&self.expire_ms)
    }
}

lazy_static! {
    /// TIMERS: global instance: set of timer condvars
    static ref TIMERS: UPSafeCell<BinaryHeap<TimerCondVar>> =
        unsafe { UPSafeCell::new(BinaryHeap::<TimerCondVar>::new()) };
}

/// Add a timer
pub fn add_timer(expire_ms: usize, task: Arc<TaskControlBlock>) {
    let mut timers = TIMERS.exclusive_access();
    timers.push(TimerCondVar { expire_ms, task });
}

/// Remove a timer
pub fn remove_timer(task: Arc<TaskControlBlock>) {
    let mut timers = TIMERS.exclusive_access();
    timers.retain(|entry| !Arc::ptr_eq(&entry.task, &task));
}

impl crate::hal::timer::Alarms for BinaryHeap<TimerCondVar> {
    fn len(&self) -> u64 {
        BinaryHeap::len(self) as u64
    }
    fn earliest(&self) -> u64 {
        self.peek().unwrap().expire_ms as u64
    }
    fn wake_first(&mut self) {
        wakeup_task(self.pop().unwrap().task);
    }
}

/// Equal deadlines may be dispatched in either order.
pub fn check_timer() {
    let now = get_time_ms();
    crate::kernel::timer::drain(&mut *TIMERS.exclusive_access(), now as u64);
}
