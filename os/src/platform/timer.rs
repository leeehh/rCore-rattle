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

#[allow(dead_code)]
/// The number of milliseconds per second
const MSEC_PER_SEC: usize = 1000;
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
    (time::read() as u128 * MSEC_PER_SEC as u128 / CLOCK_FREQ as u128) as usize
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
