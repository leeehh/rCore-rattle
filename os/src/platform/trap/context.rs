//! Layout contracts for the assembly trampoline and the initial SSTATUS.
use core::mem::{offset_of, size_of};
use riscv::register::sstatus;

pub use crate::kernel::trap::TrapContext;

const _: () = {
    assert!(size_of::<TrapContext>() == 37 * 8);
    assert!(offset_of!(TrapContext, sp) == 2 * 8);
    assert!(offset_of!(TrapContext, a0) == 10 * 8);
    assert!(offset_of!(TrapContext, a1) == 11 * 8);
    assert!(offset_of!(TrapContext, a2) == 12 * 8);
    assert!(offset_of!(TrapContext, a7) == 17 * 8);
    assert!(offset_of!(TrapContext, sstatus) == 32 * 8);
    assert!(offset_of!(TrapContext, sepc) == 33 * 8);
    assert!(offset_of!(TrapContext, kernel_satp) == 34 * 8);
    assert!(offset_of!(TrapContext, kernel_sp) == 35 * 8);
    assert!(offset_of!(TrapContext, trap_handler) == 36 * 8);
};

impl TrapContext {
    /// Snapshot the board status and construct a user return frame.
    pub fn app_init_context(
        entry: usize,
        sp: usize,
        arg: usize,
        kernel_satp: usize,
        kernel_sp: usize,
        trap_handler: usize,
    ) -> Self {
        crate::kernel::trap::thread(
            entry as u64,
            sp as u64,
            arg as u64,
            sstatus::read().bits() as u64,
            kernel_satp as u64,
            kernel_sp as u64,
            trap_handler as u64,
        )
    }
}
