//! RV64 access to an embedded image and the fixed user application window.

use crate::kernel::loader::{APP_BASE, APP_SIZE_LIMIT};
use core::arch::asm;

/// Exclusive access to the destination while the application is installed.
pub struct Window {
    source: *const u8,
    len: u64,
}

impl Window {
    /// Open one image from the linker table.
    ///
    /// # Safety
    /// While this port is in use, the image must remain readable for `len`
    /// bytes and disjoint from the entire writable application window. The
    /// calling hart must have exclusive access to that window.
    pub unsafe fn new(source: u64, len: u64) -> Self {
        assert!(len <= APP_SIZE_LIMIT);
        Self {
            source: source as *const u8,
            len,
        }
    }

    fn store(&mut self, offset: u64, value: u8) {
        assert!(offset < APP_SIZE_LIMIT);
        // SAFETY: new grants exclusive access and the offset is in bounds.
        unsafe { ((APP_BASE + offset) as *mut u8).write(value) }
    }
}

impl crate::hal::loader::Window for Window {
    fn clear_byte(&mut self, offset: u64) {
        self.store(offset, 0);
    }

    fn read_byte(&self, offset: u64) -> u8 {
        assert!(offset < self.len);
        // SAFETY: the source outlives the load and is disjoint from all stores.
        unsafe { self.source.add(offset as usize).read() }
    }

    fn write_byte(&mut self, offset: u64, value: u8) {
        self.store(offset, value);
    }

    fn fence_i(&mut self) {
        // SAFETY: fence.i synchronizes this hart's fetches after the stores.
        unsafe { asm!("fence.i", options(nostack)) }
    }
}
