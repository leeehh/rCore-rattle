//@ #![dialect(Rust)]
//! Dispatch the RV64 syscall ABI used by the chapter 2 applications.

mod fs;
mod process;

use super::trap::UNKNOWN_SYSCALL;
use crate::hal::syscall::SyscallPort;

const SYSCALL_WRITE: u64 = 64;
const SYSCALL_EXIT: u64 = 93;

/// Return the trap action and, for a returning call only, the new a0.
//@ #[total]
pub fn syscall<P: SyscallPort>(port: &mut P, id: u64, a0: u64, a1: u64, a2: u64) -> (u8, u64)
//@ requires idle { P-SyscallPort.event port.old ≡ specs.idle_event }
//@ ensures dispatch { result.0 ≡ specs.syscall_action id a0 }
//@ ensures returning { result.0 ≡ 0 → result.1 ≡ a2 }
//@ ensures effects { P-SyscallPort.event port.new ≡ specs.syscall_event result.0 a0 a1 a2 }
{
    match id {
        SYSCALL_WRITE => fs::sys_write(port, a0, a1, a2),
        SYSCALL_EXIT => (process::sys_exit(port, a0), 0),
        _ => (UNKNOWN_SYSCALL, 0),
    }
}
