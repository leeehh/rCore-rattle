//@ #![dialect(Rust)]
//! Chapter 3 has only one writable file descriptor.

use crate::hal::syscall::SyscallPort;
use crate::kernel::trap::{BAD_FD, WRITE};

const FD_STDOUT: u64 = 1;

/// A successful write returns the requested byte count.
//@ #[total]
pub fn sys_write<P: SyscallPort>(port: &mut P, fd: u64, addr: u64, len: u64) -> (u8, u64)
//@ requires idle { P-SyscallPort.event port.old ≡ specs.syscall.idle_event }
//@ ensures keep { P-SyscallPort.counts port.new ≡ P-SyscallPort.counts port.old × P-SyscallPort.inputs port.new ≡ P-SyscallPort.inputs port.old }
//@ ensures descriptor { result.0 ≡ cond (eqb fd 1) 0 6 }
//@ ensures count { result.0 ≡ 0 → result.1 ≡ len }
//@ ensures output { P-SyscallPort.event port.new ≡ cond (eqb fd 1) (specs.syscall.write_event addr len) specs.syscall.trace_event }
{
    port.trace_write();
    if fd == FD_STDOUT {
        port.write_user(addr, len);
        (WRITE, len)
    } else {
        (BAD_FD, 0)
    }
}
