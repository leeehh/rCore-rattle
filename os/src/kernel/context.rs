//@ #![dialect(Rust)]
//! 14-word continuation transferred by task/switch.S.

/// Kernel continuation in the order used by switch.S.
#[repr(C)]
pub struct TaskContext {
    /// Saved return address.
    pub ra: u64,
    /// Saved stack pointer.
    pub sp: u64,
    /// Callee-saved registers s0 to s11.
    pub s: [u64; 12],
}

/// Independent stack slots descend from the trampoline. A guard page
/// separates adjacent stacks in the kernel page table.
//@ #[total]
pub fn stack_top(id: u64) -> u64
//@ requires slot { id < 3947580 }
//@ ensures top { result + id * 69632 ≡ 0xffff_ffff_ffff_f000 }
//@ ensures fits { 0xffff_ffc0_0000_0000 + 69632 ≤ result }
{
    0xffff_ffff_ffff_f000 - id * 69632
}

//@ #[total]
pub fn initial(kernel_sp: u64, trap_return: u64) -> TaskContext
//@ ensures saved { result.ra ≡ trap_return × result.sp ≡ kernel_sp × result.s ≡ specs.hart.zeros 12 }
{
    TaskContext {
        ra: trap_return,
        sp: kernel_sp,
        s: [0; 12],
    }
}
