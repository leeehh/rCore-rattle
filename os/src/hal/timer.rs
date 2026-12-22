//@ #![dialect(Rust)]
//! Supervisor timer interface. Time is sampled at the SBI request boundary.

/// The QEMU virt board uses 12,500,000 counter ticks per second.
pub const FREQUENCY: u64 = 12_500_000;

//@ #[total]
pub fn slice_ticks() -> u64
//@ ensures ticks { result ≡ 125000 }
{
    FREQUENCY / 100
}

pub trait Clock {
    //@ ghost enabled: { Self → Bool };
    //@ ghost ticks: { Self → ℕ };
    //@ ghost period: { Self → ℕ };
    //@ ghost deadline: { Self → ℕ };
    //@ ghost pending: { Self → Bool };
    //@ ghost armed: { Self → Bool };

    fn enable(&mut self)
    //@ requires off { enabled self.old ≡ false }
    //@ ensures on { enabled self.new ≡ true }
    //@ ensures state { ticks self.new ≡ ticks self.old × period self.new ≡ period self.old × pending self.new ≡ pending self.old }
    ;

    fn sample(&self) -> u64
//@ requires on { enabled self.now ≡ true }
    //@ ensures reading { result ≡ ticks self.now }
    ;

    fn interval(&self) -> u64
//@ ensures frequency { result ≡ period self.now × 0 < result }
    ;

    fn set(&mut self, at: u64)
    //@ requires on { enabled self.old ≡ true }
    //@ requires future { at ≡ specs.next_deadline (ticks self.old) (period self.old) }
    //@ ensures ready { armed self.new ≡ true × enabled self.new ≡ true × pending self.new ≡ false }
    //@ ensures schedule { ticks self.new ≡ ticks self.old × period self.new ≡ period self.old × deadline self.new ≡ at }
    ;
}

/// Observe one arbitrary registration in the deadline heap. A registration
/// is identified by a TCB incarnation, not by its reusable numeric TID.
/// delivered counts wakeups during this drain, including a direct handoff.
pub trait Alarms {
    //@ ghost count: { Self → ℕ };
    //@ ghost first: { Self → ℕ };
    //@ ghost expiry: { Self → ℕ };
    //@ ghost present: { Self → Bool };
    //@ ghost delivered: { Self → ℕ };

    fn len(&self) -> u64
    //@ ensures size { result ≡ count self.now }
    //@ ensures member { present self.now ≡ true → 0 < result }
    ;

    fn earliest(&self) -> u64
    //@ requires nonempty { 0 < count self.now }
    //@ ensures first_time { result ≡ first self.now }
    //@ ensures minimum { present self.now ≡ true → result ≤ expiry self.now }
    ;

    fn wake_first(&mut self)
    //@ requires nonempty { 0 < count self.old }
    //@ ensures size { count self.new + 1 ≡ count self.old }
    //@ ensures member { present self.new ≡ true → 0 < count self.new }
    //@ ensures stable { expiry self.new ≡ expiry self.old }
    //@ ensures popped {
    //@    (present self.old ≡ true × present self.new ≡ false
    //@       × expiry self.old ≡ first self.old × delivered self.new ≡ delivered self.old + 1)
    //@    ⊎ (present self.new ≡ present self.old × delivered self.new ≡ delivered self.old)
    //@ }
    ;
}
