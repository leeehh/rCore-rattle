//@ #![dialect(Rust)]
//! Supervisor timer interface. Time is sampled at the SBI request boundary.

/// QEMU virt timebase-frequency in ticks per microsecond.
pub const TICKS_PER_US: u64 = 10;

/// Board policy for 100 time slices per second, expressed in counter ticks.
/// The scheduler itself only sees a Clock with an arbitrary positive period.
//@ #[total]
pub fn slice_ticks() -> u64
//@ ensures ticks { result ≡ 100000 }
{
    TICKS_PER_US * 10_000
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
