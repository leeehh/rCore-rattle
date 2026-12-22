//@ #![dialect(Rust)]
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
