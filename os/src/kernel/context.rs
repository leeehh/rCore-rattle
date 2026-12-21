//@ #![dialect(Rust)]
//! Saved kernel continuation, matching switch.S.

use super::{loader, trap::TrapContext};

#[repr(C)]
pub struct TaskContext {
    pub ra: u64,
    pub sp: u64,
    pub s: [u64; 12],
}

/// Linker-reserved stacks are consecutive and disjoint. The first switch
/// loads __restore as the return address, with sp pointing to the trap frame.
//@ #[total]
pub fn initial(
    id: u64,
    users: u64,
    stacks: u64,
    status: u64,
    restore: u64,
) -> (TrapContext, TaskContext)
//@ requires index { id < 16 }
//@ requires layout { users + 65536 ≤ stacks × stacks + 131072 ≤ 0x80400000 }
//@ ensures entry { result.0.sepc ≡ specs.slot id }
//@ ensures stack { result.0.sp ≡ users + (id + 1) * 4096 × result.0.sp ≤ stacks }
//@ ensures packed { result.0.sstatus ≡ bit_and status 0xffff_ffff_ffff_feff }
//@ ensures user { bit_and result.0.sstatus 0x100 ≡ 0 }
//@ ensures args { result.0.a0 ≡ 0 × result.0.a1 ≡ 0 × result.0.a2 ≡ 0 × result.0.a7 ≡ 0 }
//@ ensures saved { result.1.ra ≡ restore × result.1.s ≡ specs.syscall.zeros 12 }
//@ ensures frame { result.1.sp + 272 ≡ stacks + (id + 1) * 8192 }
//@ ensures owns { stacks + id * 8192 ≤ result.1.sp × result.1.sp + 272 ≤ 0x80400000 }
{
    let user_sp = users + ((id + 1) << 12);
    let kernel_sp = stacks + ((id + 1) << 13);
    let frame = TrapContext::app_init_context(loader::entry(id), user_sp, status);
    let context = TaskContext {
        ra: restore,
        sp: kernel_sp - 272,
        s: [0; 12],
    };
    (frame, context)
}
