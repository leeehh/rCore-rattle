//@ #![dialect(Rust)]
//! Single-hart synchronization decisions. Only the deployment adapters own
//! TCB references or switch kernel stacks.

use crate::hal::sync::{Monitor, Waiters};

pub const GRANT: u8 = 0;
pub const YIELD: u8 = 1;
pub const PARK: u8 = 2;

/// Try once. A spin-style lock retries after yielding. A blocking lock
/// resumes already owning the grant issued by unlock.
//@ #[total]
pub fn lock<Q: Waiters>(q: &mut Q, held: &mut bool, blocking: bool) -> u8
//@ requires room { blocking ≡ true → held.old ≡ true → Q-Waiters.size q.old < Q-Waiters.limit q.old }
//@ ensures decision { result ≡ specs.sync.action held.old blocking }
//@ ensures locked { held.new ≡ true }
//@ ensures other { result ≢ 2 → q.new ≡ q.old }
//@ ensures parked {
//@     result ≡ 2 → Q-Waiters.size q.new ≡ Q-Waiters.size q.old + 1
//@     × Q-Waiters.ids q.new (Q-Waiters.size q.old) ≡ Q-Waiters.caller q.old
//@     × specs.sync.Prefix (Q-Waiters.size q.old) (Q-Waiters.ids q.old) (Q-Waiters.ids q.new)
//@ }
{
    if !*held {
        *held = true;
        return GRANT;
    }
    if !blocking {
        return YIELD;
    }
    q.push();
    PARK
}

/// The grant travels with the selected waiter. There is no unlocked state
/// between a release and the handoff to an existing waiter.
//@ #[total]
pub fn unlock<Q: Waiters>(q: &mut Q, held: &mut bool)
//@ requires owner { held.old ≡ true }
//@ ensures state { (held.new ≡ true) ↔ (0 < Q-Waiters.size q.old) }
//@ ensures empty { Q-Waiters.size q.old ≡ 0 → q.new ≡ q.old }
//@ ensures transfer {
//@     0 < Q-Waiters.size q.old → Q-Waiters.size q.new + 1 ≡ Q-Waiters.size q.old
//@     × Q-Waiters.selected q.new ≡ Q-Waiters.ids q.old 0 × Q-Waiters.granted q.new ≡ true
//@     × specs.sync.Suffix (Q-Waiters.size q.new) (Q-Waiters.ids q.old) (Q-Waiters.ids q.new)
//@ }
{
    if q.len() == 0 {
        *held = false;
    } else {
        q.wake(true);
    }
}

/// Signed RV64 semaphore count represented by adding 2^63. In stable
/// states a deficit of n is exactly n waiters, a surplus is free permits.
pub const ZERO: u64 = 0x8000_0000_0000_0000;

//@ #[total]
pub fn initial(permits: u64) -> u64
//@ requires positive_range { permits < 2 ^ 63 }
//@ ensures empty { specs.sync.debt result ≡ 0 }
//@ ensures exact { specs.sync.available result ≡ permits }
{
    ZERO + permits
}

/// Invoked after admission by the detector. A false return means that
/// the caller has been queued and must block until a permit is handed off.
//@ #[total]
pub fn down<Q: Waiters>(q: &mut Q, count: &mut u64) -> bool
//@ requires stable { Q-Waiters.size q.old ≡ specs.sync.debt count.old × 0 < count.old }
//@ requires room { count.old ≤ specs.sync.zero → Q-Waiters.size q.old < Q-Waiters.limit q.old }
//@ ensures decreased { count.new + 1 ≡ count.old }
//@ ensures balance { Q-Waiters.size q.new ≡ specs.sync.debt count.new }
//@ ensures acquired { (result ≡ true) ↔ (0 < specs.sync.available count.old) }
//@ ensures immediate { result ≡ true → q.new ≡ q.old }
//@ ensures waiting {
//@     result ≡ false → Q-Waiters.size q.new ≡ Q-Waiters.size q.old + 1
//@     × Q-Waiters.ids q.new (Q-Waiters.size q.old) ≡ Q-Waiters.caller q.old
//@     × specs.sync.Prefix (Q-Waiters.size q.old) (Q-Waiters.ids q.old) (Q-Waiters.ids q.new)
//@ }
{
    *count -= 1;
    if *count < ZERO {
        q.push();
        return false;
    }
    true
}

//@ #[total]
pub fn up<Q: Waiters>(q: &mut Q, count: &mut u64)
//@ requires stable { Q-Waiters.size q.old ≡ specs.sync.debt count.old × count.old + 1 < 2 ^ 64 }
//@ ensures increased { count.new ≡ count.old + 1 }
//@ ensures balance { Q-Waiters.size q.new ≡ specs.sync.debt count.new }
//@ ensures free { Q-Waiters.size q.old ≡ 0 → q.new ≡ q.old × specs.sync.available count.new ≡ specs.sync.available count.old + 1 }
//@ ensures transfer {
//@     0 < Q-Waiters.size q.old → Q-Waiters.size q.new + 1 ≡ Q-Waiters.size q.old
//@     × Q-Waiters.selected q.new ≡ Q-Waiters.ids q.old 0 × Q-Waiters.granted q.new ≡ true
//@     × specs.sync.Suffix (Q-Waiters.size q.new) (Q-Waiters.ids q.old) (Q-Waiters.ids q.new)
//@ }
{
    *count += 1;
    if *count <= ZERO {
        q.wake(true);
    }
}

//@ #[total]
pub fn signal<Q: Waiters>(q: &mut Q)
//@ ensures lost { Q-Waiters.size q.old ≡ 0 → q.new ≡ q.old }
//@ ensures notify {
//@     0 < Q-Waiters.size q.old → Q-Waiters.size q.new + 1 ≡ Q-Waiters.size q.old
//@     × Q-Waiters.selected q.new ≡ Q-Waiters.ids q.old 0 × Q-Waiters.granted q.new ≡ false
//@     × specs.sync.Suffix (Q-Waiters.size q.new) (Q-Waiters.ids q.old) (Q-Waiters.ids q.new)
//@ }
{
    if q.len() != 0 {
        q.wake(false);
    }
}

/// No scheduling point between release and registration. Each observation
/// after suspend is conditional on this invocation eventually resuming.
//@ #[total]
pub fn wait<M: Monitor>(m: &mut M)
//@ requires owner { M-Monitor.held m.old ≡ true × M-Monitor.queued m.old ≡ false × M-Monitor.notified m.old ≡ false }
//@ ensures resumed { M-Monitor.notified m.new ≡ true × M-Monitor.queued m.new ≡ false }
//@ ensures ownership { M-Monitor.held m.new ≡ true }
{
    m.release();
    m.enroll();
    m.suspend();
    m.reacquire();
}
