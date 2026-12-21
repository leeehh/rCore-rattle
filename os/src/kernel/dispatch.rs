//@ #![dialect(Rust)]
//! One trap transaction before the assembly boundary. A paused yield
//! returns only when this hart re-enters the suspended kernel stack.

use super::{
    task::Scheduler,
    timer,
    trap::{self, TrapContext},
};
use crate::hal::{syscall::SyscallPort, timer::Clock};

/// A direct return (or panic) needs no switch. Sixteen means completion.
pub const KEEP: u64 = 17;

//@ #[total]
pub fn on_trap<P: SyscallPort, T: Clock>(
    tasks: &mut Scheduler,
    port: &mut P,
    clock: &mut T,
    cx: &mut TrapContext,
    cause: u64,
) -> (u8, u64)
//@ requires live { specs.scheduler.SchedLive tasks.old }
//@ requires on { T-Clock.enabled clock.old ≡ true }
//@ requires idle { P-SyscallPort.event port.old ≡ specs.syscall.idle_event }
//@ requires pc { cause ≡ 8 → cx.old.sepc + 4 < 2 ^ 64 }
//@ ensures action { result.0 ≡ specs.syscall.trap_action cause cx.old.a7 cx.old.a0 }
//@ ensures frame { cx.new ≡ specs.syscall.trap_frame cx.old cause result.0 (P-SyscallPort.counts port.old) (P-SyscallPort.inputs port.old) }
//@ ensures counts { P-SyscallPort.counts port.new ≡ specs.syscall.after_counts (P-SyscallPort.counts port.old) cause cx.old.a7 }
//@ ensures effects { P-SyscallPort.event port.new ≡ specs.syscall.syscall_event result.0 cx.old.a0 cx.old.a1 cx.old.a2 (P-SyscallPort.inputs port.old) }
//@ ensures decision { specs.decide tasks.old result.0 result.1 tasks.new }
//@ ensures scheduled { result.1 < 16 → specs.scheduler.SchedLive tasks.new }
//@ ensures complete { result.1 ≡ 16 → specs.scheduler.Exhausted tasks.new }
//@ ensures alarm {
//@     result.0 ≡ 8 → T-Clock.armed clock.new ≡ true × T-Clock.pending clock.new ≡ false
//@        × T-Clock.deadline clock.new ≡ specs.next_deadline (T-Clock.ticks clock.old) (T-Clock.period clock.old)
//@ }
//@ ensures enabled { T-Clock.enabled clock.new ≡ true }
//@ ensures other { (result.0 ≡ 8 → ⊥) → clock.new ≡ clock.old }
{
    let action = trap::handle(port, cx, cause);
    let next = match action {
        trap::TIMER => {
            timer::program(clock);
            tasks.schedule(false)
        }
        trap::YIELD => tasks.schedule(false),
        trap::EXIT | trap::STORE | trap::ILLEGAL => tasks.schedule(true),
        _ => KEEP,
    };
    (action, next)
}
