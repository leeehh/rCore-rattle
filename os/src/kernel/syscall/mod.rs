//@ #![dialect(Rust)]
//! Dispatch the RV64 syscall ABI after accounting for the caller's ECALL.
mod count;
mod fs;
mod process;

use super::trap::{TIME, TRACE, UNKNOWN_SYSCALL, YIELD};
use crate::hal::syscall::SyscallPort;

const SYSCALL_WRITE: u64 = 64;
const SYSCALL_EXIT: u64 = 93;
const SYSCALL_YIELD: u64 = 124;
const SYSCALL_GET_TIME: u64 = 169;
const SYSCALL_TRACE: u64 = 410;

//@ #[total]
pub fn syscall<P: SyscallPort>(port: &mut P, id: u64, a0: u64, a1: u64, a2: u64) -> (u8, u64)
//@ requires idle { P-SyscallPort.event port.old ≡ specs.syscall.idle_event }
//@ ensures dispatch { result.0 ≡ specs.syscall.syscall_action id a0 }
//@ ensures write { result.0 ≡ 0 → result.1 ≡ a2 }
//@ ensures time { result.0 ≡ 9 → result.1 ≡ 0 }
//@ ensures reply { result.0 ≡ 10 → result.1 ≡ specs.syscall.trace_value a0 a1 (P-SyscallPort.counts port.new) (P-SyscallPort.inputs port.old) }
//@ ensures recorded { P-SyscallPort.counts port.new ≡ specs.syscall.recorded (P-SyscallPort.counts port.old) id }
//@ ensures effects { P-SyscallPort.event port.new ≡ specs.syscall.syscall_event result.0 a0 a1 a2 (P-SyscallPort.inputs port.old) }
//@ ensures inputs { P-SyscallPort.inputs port.new ≡ P-SyscallPort.inputs port.old }
{
    count::record(port, id);
    match id {
        SYSCALL_WRITE => fs::sys_write(port, a0, a1, a2),
        SYSCALL_EXIT => (process::sys_exit(port, a0), 0),
        SYSCALL_YIELD => {
            port.report_yield();
            (YIELD, 0)
        }
        SYSCALL_GET_TIME => {
            process::sys_get_time(port, a0);
            (TIME, 0)
        }
        SYSCALL_TRACE => (TRACE, process::sys_trace(port, a0, a1, a2)),
        _ => (UNKNOWN_SYSCALL, 0),
    }
}
