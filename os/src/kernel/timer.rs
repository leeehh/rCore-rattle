//@ #![dialect(Rust)]
//! Read the timebase from the device tree for both milliseconds and timer ticks.

/// The reference divides by the number of whole ticks per millisecond.
//@ #[total]
pub fn millis(ticks: u64, frequency: u64) -> u64
//@ requires resolution { 1000 ≤ frequency }
//@ ensures quotient { result ≡ ticks / (frequency / 1000) }
{
    ticks / (frequency / 1000)
}

/// The next tick is relative to the fresh hardware timestamp.
//@ #[total]
pub fn deadline(ticks: u64, frequency: u64) -> u64
//@ requires resolution { 1000 ≤ frequency }
//@ requires room { ticks + frequency / 100 < 2 ^ 64 }
//@ ensures exact { result ≡ ticks + frequency / 100 }
//@ ensures future { ticks < result }
{
    ticks + frequency / 100
}

//@ #[total]
pub fn due(expiry: u64, now: u64) -> bool
//@ ensures expired { (result ≡ true) ↔ (expiry ≤ now) }
{
    expiry <= now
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
