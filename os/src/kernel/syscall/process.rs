//@ #![dialect(Rust)]
//! Task exit, time and trace syscalls.

use crate::hal::syscall::SyscallPort;
use crate::kernel::trap::EXIT;

/// Request the next application without resuming the caller.
//@ #[total]
pub fn sys_exit<P: SyscallPort>(port: &mut P, raw: u64) -> u8
//@ requires idle { P-SyscallPort.event port.old ≡ specs.syscall.idle_event }
//@ ensures keep { P-SyscallPort.counts port.new ≡ P-SyscallPort.counts port.old × P-SyscallPort.inputs port.new ≡ P-SyscallPort.inputs port.old }
//@ ensures retired { result ≡ 1 }
//@ ensures status { P-SyscallPort.event port.new ≡ specs.syscall.exit_event (specs.syscall.exit_code raw) }
{
    port.report_exit(raw as i32);
    EXIT
}

/// Convert the 10 MHz virt timebase without overflowing a 64-bit product.
//@ #[total]
pub fn sys_get_time<P: SyscallPort>(port: &mut P, address: u64)
//@ requires idle { P-SyscallPort.event port.old ≡ specs.syscall.idle_event }
//@ ensures stamp { P-SyscallPort.event port.new ≡ specs.syscall.time_event address (P-SyscallPort.inputs port.old) }
//@ ensures keep { P-SyscallPort.counts port.new ≡ P-SyscallPort.counts port.old × P-SyscallPort.inputs port.new ≡ P-SyscallPort.inputs port.old }
{
    let us = port.read_ticks() / crate::hal::timer::TICKS_PER_US;
    port.write_time(address, us / 1_000_000, us % 1_000_000);
}

/// Request 2 reads the already incremented row of the active task.
//@ #[total]
pub fn sys_trace<P: SyscallPort>(port: &mut P, request: u64, id: u64, value: u64) -> u64
//@ requires idle { P-SyscallPort.event port.old ≡ specs.syscall.idle_event }
//@ ensures access { P-SyscallPort.event port.new ≡ specs.syscall.trace_access request id value (P-SyscallPort.inputs port.old) }
//@ ensures reply { result ≡ specs.syscall.trace_value request id (P-SyscallPort.counts port.old) (P-SyscallPort.inputs port.old) }
//@ ensures keep { P-SyscallPort.counts port.new ≡ P-SyscallPort.counts port.old × P-SyscallPort.inputs port.new ≡ P-SyscallPort.inputs port.old }
{
    port.trace_request();
    match request {
        0 => port.read_byte(id) as u64,
        1 => {
            port.write_byte(id, value as u8);
            0
        }
        2 => super::count::query(port, id),
        _ => 0xffff_ffff_ffff_ffff,
    }
}
