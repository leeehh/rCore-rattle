//@ #![dialect(Rust)]
//! One exclusive borrow of an object's wait queue on a non-preemptible hart.

pub trait Waiters {
    //@ ghost size: { Self → ℕ };
    //@ ghost limit: { Self → ℕ };
    //@ ghost ids: { Self → ℕ → ℕ };
    //@ ghost caller: { Self → ℕ };
    //@ ghost selected: { Self → ℕ };
    //@ ghost granted: { Self → Bool };

    fn len(&self) -> u64
//@ ensures length { result ≡ size self.now }
    ;

    /// Append the running TCB. The caller will drop the borrow before switching.
    fn push(&mut self)
    //@ requires room { size self.old < limit self.old }
    //@ ensures next { size self.new ≡ size self.old + 1 }
    //@ ensures tail { ids self.new (size self.old) ≡ caller self.old }
    //@ ensures keep { specs.sync.Prefix (size self.old) (ids self.old) (ids self.new) }
    ;

    /// Remove only the front TCB. For a handoff, credit that TCB before
    /// putting it on the ready queue. A condition signal conveys no credit.
    fn wake(&mut self, grant: bool)
    //@ requires present { 0 < size self.old }
    //@ ensures rest { size self.new + 1 ≡ size self.old }
    //@ ensures front { selected self.new ≡ ids self.old 0 × granted self.new ≡ grant }
    //@ ensures keep { specs.sync.Suffix (size self.new) (ids self.old) (ids self.new) }
    ;
}

/// Per-invocation observations. Returning from suspend requires that this
/// waiter's notification has occurred. Reacquisition may itself suspend.
pub trait Monitor {
    //@ ghost held: { Self → Bool };
    //@ ghost queued: { Self → Bool };
    //@ ghost notified: { Self → Bool };

    fn release(&mut self)
    //@ requires start { held self.old ≡ true × queued self.old ≡ false × notified self.old ≡ false }
    //@ ensures open { held self.new ≡ false × queued self.new ≡ false × notified self.new ≡ false }
    ;

    fn enroll(&mut self)
    //@ requires open { held self.old ≡ false × queued self.old ≡ false × notified self.old ≡ false }
    //@ ensures listed { held self.new ≡ false × queued self.new ≡ true × notified self.new ≡ false }
    ;

    fn suspend(&mut self)
    //@ requires listed { held self.old ≡ false × queued self.old ≡ true × notified self.old ≡ false }
    //@ ensures resumed { held self.new ≡ false × queued self.new ≡ false × notified self.new ≡ true }
    ;

    fn reacquire(&mut self)
    //@ requires resumed { held self.old ≡ false × queued self.old ≡ false × notified self.old ≡ true }
    //@ ensures returned { held self.new ≡ true × queued self.new ≡ false × notified self.new ≡ true }
    ;
}
