//@ #![dialect(Rust)]
//! Decode the raw scause CSR and update the saved user frame in place.

mod context;

pub use self::context::TrapContext;
use super::syscall;
use crate::hal::syscall::SyscallPort;

/// Resume the caller after a successful write.
pub const WRITE: u8 = 0;
/// Retire the caller after reporting its exit status.
pub const EXIT: u8 = 1;
/// Kill the caller on a store fault or store page fault.
pub const STORE: u8 = 2;
/// Kill the caller on an illegal instruction.
pub const ILLEGAL: u8 = 3;
/// Panic on an unsupported trap.
pub const UNSUPPORTED: u8 = 4;
/// Panic on an unsupported system call.
pub const UNKNOWN_SYSCALL: u8 = 5;
/// Panic on a write to any descriptor except stdout.
pub const BAD_FD: u8 = 6;

const USER_ENV_CALL: u64 = 8;
const STORE_FAULT: u64 = 7;
const STORE_PAGE_FAULT: u64 = 15;
const ILLEGAL_INSTRUCTION: u64 = 2;

/// Defer writing a0 until the suspended task regains control.
pub const YIELD: u8 = 7;
/// Rearm the supervisor timer, then preempt the current task.
pub const TIMER: u8 = 8;
pub const TIME: u8 = 9;
pub const TRACE: u8 = 10;
const SUPERVISOR_TIMER: u64 = 0x8000_0000_0000_0005;

/// Keep all interrupted registers intact on the timer path. Only a user
/// ECALL advances sepc. The scheduler releases the port before switching.
//@ #[total]
pub fn handle<P: SyscallPort>(port: &mut P, cx: &mut TrapContext, cause: u64) -> u8
//@ requires idle { P-SyscallPort.event port.old ≡ specs.syscall.idle_event }
//@ requires pc { cause ≡ 8 → cx.old.sepc + 4 < 2 ^ 64 }
//@ ensures choice { result ≡ specs.syscall.trap_action cause cx.old.a7 cx.old.a0 }
//@ ensures frame { cx.new ≡ specs.syscall.trap_frame cx.old cause result (P-SyscallPort.counts port.old) (P-SyscallPort.inputs port.old) }
//@ ensures counts { P-SyscallPort.counts port.new ≡ specs.syscall.after_counts (P-SyscallPort.counts port.old) cause cx.old.a7 }
//@ ensures effects { P-SyscallPort.event port.new ≡ specs.syscall.syscall_event result cx.old.a0 cx.old.a1 cx.old.a2 (P-SyscallPort.inputs port.old) }
//@ ensures inputs { P-SyscallPort.inputs port.new ≡ P-SyscallPort.inputs port.old }
{
    match cause {
        USER_ENV_CALL => {
            cx.sepc += 4;
            let (action, value) = syscall::syscall(port, cx.a7, cx.a0, cx.a1, cx.a2);
            if action == WRITE || action == TIME || action == TRACE {
                cx.a0 = value;
            }
            action
        }
        STORE_FAULT | STORE_PAGE_FAULT => STORE,
        ILLEGAL_INSTRUCTION => ILLEGAL,
        SUPERVISOR_TIMER => TIMER,
        _ => UNSUPPORTED,
    }
}

/// Called only after the yielding task has resumed its kernel continuation.
//@ #[total]
pub fn resume_yield(cx: &mut TrapContext)
//@ ensures returned { cx.new ≡ specs.syscall.yield_frame cx.old }
{
    cx.a0 = 0;
}
