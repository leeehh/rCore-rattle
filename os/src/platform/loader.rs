//! RV64 access to an embedded image and the fixed user application window.

use crate::kernel::loader::{self, APP_BASE, APP_SIZE_LIMIT};
use core::arch::asm;

/// Exclusive access to the destination while the application is installed.
pub struct Window {
    base: u64,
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
    pub unsafe fn new(base: u64, source: u64, len: u64) -> Self {
        assert!(len <= APP_SIZE_LIMIT);
        Self {
            base,
            source: source as *const u8,
            len,
        }
    }

    fn store(&mut self, offset: u64, value: u8) {
        assert!(offset < APP_SIZE_LIMIT);
        // SAFETY: new grants exclusive access and the offset is in bounds.
        unsafe { ((self.base + offset) as *mut u8).write(value) }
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
}

unsafe extern "C" {
    static _num_app: [u64; 18];
}

pub(super) fn image_count() -> u64 {
    // SAFETY: build.rs emits a count, n+1 pointers, and zero padding.
    let total = unsafe { _num_app[0] };
    assert!((1..=16).contains(&total));
    total
}

/// Created only at boot, before a task can fetch instructions.
pub(super) struct Images;

impl crate::hal::loader::Images for Images {
    fn install(&mut self, id: u64, base: u64) {
        assert!(id < image_count() && base == loader::entry(id));
        // SAFETY: the index is in the valid prefix of the static table.
        let i = id as usize;
        let (start, end) = unsafe { (_num_app[i + 1], _num_app[i + 2]) };
        assert!(start < end && end <= APP_BASE);
        // SAFETY: the linker keeps every embedded image below all slots.
        let mut window = unsafe { Window::new(base, start, end - start) };
        loader::load(&mut window, base, end - start);
    }

    fn fence_i(&mut self) {
        // SAFETY: the single hart is the only writer and instruction consumer.
        unsafe { asm!("fence.i", options(nostack)) }
    }
}
