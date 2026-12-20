//@ #![dialect(Rust)]
//! Terminate an application with its signed RV64 syscall status.

use crate::hal::syscall::SyscallPort;
use crate::kernel::trap::EXIT;

/// Request the next application without resuming the caller.
//@ #[total]
pub fn sys_exit<P: SyscallPort>(port: &mut P, raw: u64) -> u8
//@ requires idle { P-SyscallPort.event port.old ≡ specs.idle_event }
//@ ensures retired { result ≡ 1 }
//@ ensures status { P-SyscallPort.event port.new ≡ specs.exit_event (specs.exit_code raw) }
{
    port.report_exit(raw as i32);
    EXIT
}
