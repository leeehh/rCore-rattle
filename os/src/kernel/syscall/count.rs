//@ #![dialect(Rust)]
//! One task's row. Reading a trace count includes the query itself.

use crate::hal::syscall::SyscallPort;

//@ #[total]
pub fn record<P: SyscallPort>(port: &mut P, id: u64)
//@ ensures recorded { P-SyscallPort.counts port.new ≡ specs.syscall.recorded (P-SyscallPort.counts port.old) id }
//@ ensures idle { P-SyscallPort.event port.new ≡ P-SyscallPort.event port.old }
//@ ensures keep { P-SyscallPort.inputs port.new ≡ P-SyscallPort.inputs port.old }
{
    if id < 411 {
        let value = port.read_count(id);
        let next = if value == 0xffff_ffff_ffff_ffff {
            0
        } else {
            value + 1
        };
        port.write_count(id, next);
    }
}

//@ #[total]
pub fn query<P: SyscallPort>(port: &P, id: u64) -> u64
//@ ensures counted { result ≡ specs.syscall.at_id (P-SyscallPort.counts port.now) id }
{
    if id < 411 {
        port.read_count(id)
    } else {
        0
    }
}
