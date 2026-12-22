//! Layout contracts for switch.S and addresses supplied by the linker.
use crate::kernel::context;
use crate::platform::trap::trap_return;
use core::mem::{offset_of, size_of};

pub use context::TaskContext;

const _: () = {
    assert!(size_of::<TaskContext>() == 14 * 8);
    assert!(offset_of!(TaskContext, ra) == 0);
    assert!(offset_of!(TaskContext, sp) == 8);
    assert!(offset_of!(TaskContext, s) == 16);
};

impl TaskContext {
    /// Storage written by __switch before the first restore.
    pub fn zero_init() -> Self {
        context::initial(0, 0)
    }

    /// The first switch returns to trap_return on the empty kernel stack.
    pub fn goto_trap_return(kstack_ptr: usize) -> Self {
        context::initial(kstack_ptr as u64, trap_return as *const () as u64)
    }
}
