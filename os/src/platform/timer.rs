//! QEMU virt exposes a 10 MHz timebase. The integration test reads its DTB.
use super::sbi;
use riscv::register::{sie, time};

pub(super) struct Timer;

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
