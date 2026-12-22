//! Interior mutability for one hart with kernel preemption disabled.

use core::cell::{RefCell, RefMut};

/// An exclusive kernel borrow. A second borrow before release panics.
pub struct UPSafeCell<T> {
    inner: RefCell<T>,
}

// SAFETY: creation is restricted to callers that uphold the single-hart
// exclusion contract, including while a task is about to block.
unsafe impl<T> Sync for UPSafeCell<T> {}

impl<T> UPSafeCell<T> {
    /// # Safety
    /// Access must be confined to one hart. No interrupt or scheduler
    /// re-entry may access the cell while an exclusive borrow is live.
    pub unsafe fn new(value: T) -> Self {
        Self {
            inner: RefCell::new(value),
        }
    }

    /// Borrow until the guard is dropped.
    pub fn exclusive_access(&self) -> RefMut<'_, T> {
        self.inner.borrow_mut()
    }
}
