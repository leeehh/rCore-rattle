//@ #![dialect(Rust)]
//! A scheduler tick is relative to a new snapshot, never to a stale deadline.

use crate::hal::timer::Clock;

/// Saturate only when the final time interval does not fit the RV64 counter.
//@ #[total]
pub fn deadline(ticks: u64, span: u64) -> u64
//@ ensures value { result ≡ specs.next_deadline ticks span }
//@ ensures after { 0 < span → ticks < 0xffffffffffffffff → ticks < result }
{
    let last: u64 = 0xffff_ffff_ffff_ffff;
    if ticks <= last - span {
        ticks + span
    } else {
        last
    }
}

/// Both boot and timer traps use the same rearm operation.
//@ #[total]
pub fn program<T: Clock>(clock: &mut T)
//@ requires on { T-Clock.enabled clock.old ≡ true }
//@ ensures armed { T-Clock.enabled clock.new ≡ true × T-Clock.armed clock.new ≡ true × T-Clock.pending clock.new ≡ false }
//@ ensures stable { T-Clock.ticks clock.new ≡ T-Clock.ticks clock.old × T-Clock.period clock.new ≡ T-Clock.period clock.old }
//@ ensures deadline { T-Clock.deadline clock.new ≡ specs.next_deadline (T-Clock.ticks clock.old) (T-Clock.period clock.old) }
{
    let span = clock.interval();
    let ticks = clock.sample();
    clock.set(deadline(ticks, span));
}

/// STIE is set before the first request, while S-mode global interrupts are off.
//@ #[total]
pub fn init<T: Clock>(clock: &mut T)
//@ requires disabled { T-Clock.enabled clock.old ≡ false }
//@ ensures stable { T-Clock.ticks clock.new ≡ T-Clock.ticks clock.old × T-Clock.period clock.new ≡ T-Clock.period clock.old }
//@ ensures armed { T-Clock.enabled clock.new ≡ true × T-Clock.armed clock.new ≡ true × T-Clock.pending clock.new ≡ false }
//@ ensures deadline { T-Clock.deadline clock.new ≡ specs.next_deadline (T-Clock.ticks clock.old) (T-Clock.period clock.old) }
{
    clock.enable();
    program(clock);
}

//@ #[total]
pub fn due(expiry: u64, now: u64) -> bool
//@ ensures expired { (result ≡ true) ↔ (expiry ≤ now) }
{
    expiry <= now
}

/// QEMU's 12,500,000 Hz counter yields exactly 12,500 ticks per ms.
//@ #[total]
pub fn millis(ticks: u64) -> u64
//@ ensures quotient { result ≡ ticks / 12500 }
{
    ticks / (crate::hal::timer::FREQUENCY / 1000)
}

/// One fixed snapshot. The postcondition is pointwise for every registration,
/// regardless of the order chosen by the heap for equal deadlines.
//@ #[total]
pub fn drain<A: crate::hal::timer::Alarms>(q: &mut A, now: u64)
//@ ensures stable { A-Alarms.expiry q.new ≡ A-Alarms.expiry q.old }
//@ ensures expired {
//@   A-Alarms.present q.old ≡ true → A-Alarms.expiry q.old ≤ now →
//@   A-Alarms.present q.new ≡ false × A-Alarms.delivered q.new ≡ A-Alarms.delivered q.old + 1
//@ }
//@ ensures future {
//@   now < A-Alarms.expiry q.old → A-Alarms.present q.new ≡ A-Alarms.present q.old
//@       × A-Alarms.delivered q.new ≡ A-Alarms.delivered q.old
//@ }
//@ ensures cancelled {
//@   A-Alarms.present q.old ≡ false → A-Alarms.present q.new ≡ false
//@       × A-Alarms.delivered q.new ≡ A-Alarms.delivered q.old
//@ }
{
    let mut left = q.len();
    while left > 0 {
        if !due(q.earliest(), now) {
            return;
        }
        q.wake_first();
        left -= 1;
    }
}
