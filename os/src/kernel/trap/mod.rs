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
/// Panic on an unsupported trap (including interrupts).
pub const UNSUPPORTED: u8 = 4;
/// Panic on an unsupported system call.
pub const UNKNOWN_SYSCALL: u8 = 5;
/// Panic on a write to any descriptor except stdout.
pub const BAD_FD: u8 = 6;

const USER_ENV_CALL: u64 = 8;
const STORE_FAULT: u64 = 7;
const STORE_PAGE_FAULT: u64 = 15;
const ILLEGAL_INSTRUCTION: u64 = 2;

/// Use the original arguments even when the result will overwrite a0.
//@ #[total]
pub fn handle<P: SyscallPort>(port: &mut P, cx: &mut TrapContext, cause: u64) -> u8
//@ requires idle { P-SyscallPort.event port.old ≡ specs.idle_event }
//@ requires pc { cause ≡ 8 → cx.old.sepc + 4 < 2 ^ 64 }
//@ ensures choice { result ≡ specs.trap_action cause cx.old.a7 cx.old.a0 }
//@ ensures frame { cx.new ≡ specs.trap_frame cx.old cause result }
//@ ensures effects { P-SyscallPort.event port.new ≡ specs.syscall_event result cx.old.a0 cx.old.a1 cx.old.a2 }
{
    match cause {
        USER_ENV_CALL => {
            cx.sepc += 4;
            let (action, value) = syscall::syscall(port, cx.a7, cx.a0, cx.a1, cx.a2);
            if action == WRITE {
                cx.a0 = value;
            }
            action
        }
        STORE_FAULT | STORE_PAGE_FAULT => STORE,
        ILLEGAL_INSTRUCTION => ILLEGAL,
        _ => UNSUPPORTED,
    }
}
