//@ #![dialect(Rust)]
/// One hart's interrupt controller while its supervisor handler is active.
pub trait Controller {
    //@ ghost stage: { Self → ℕ };
    //@ ghost source: { Self → ℕ };
    //@ ghost device: { Self → ℕ };
    //@ ghost ack: { Self → ℕ };

    fn claim(&mut self) -> u32
    //@ requires idle { stage self.old ≡ 0 }
    //@ ensures claimed { stage self.new ≡ 1 × source self.new ≡ result }
    //@ ensures pending { result ≡ source self.old × ack self.new ≡ ack self.old }
    ;

    fn dispatch(&mut self, target: u8)
    //@ requires pending { stage self.old ≡ 1 }
    //@ requires wired { 0 < target × target ≡ specs.interrupt.route (source self.old) }
    //@ ensures served { stage self.new ≡ 2 × device self.new ≡ target }
    //@ ensures identity { source self.new ≡ source self.old }
    ;

    fn complete(&mut self, id: u32)
    //@ requires handled { stage self.old ≡ 2 }
    //@ requires same { id ≡ source self.old }
    //@ ensures returned { stage self.new ≡ 3 × ack self.new ≡ id }
    //@ ensures stable { device self.new ≡ device self.old }
    ;
}

/// Configuration of the supervisor context for hart 0. "active" records
/// sources enabled at priority one since the two thresholds were set.
pub trait Setup {
    //@ ghost active: { Self → ℕ → Bool };
    //@ ghost ready: { Self → Bool };
    //@ ghost external: { Self → Bool };

    fn thresholds(&mut self, supervisor: u32, machine: u32)
    //@ requires priority { supervisor ≡ 0 × machine ≡ 1 }
    //@ ensures configured { ready self.new ≡ true × external self.new ≡ false }
    ;

    fn arm(&mut self, id: u32, priority: u32)
    //@ requires ready { ready self.old ≡ true × external self.old ≡ false }
    //@ requires routable { 0 < specs.interrupt.route id × priority ≡ 1 }
    //@ ensures stable { ready self.new ≡ true × external self.new ≡ false }
    //@ ensures set { active self.new id ≡ true }
    //@ ensures keep { (i : ℕ) → active self.old i ≡ true → active self.new i ≡ true }
    ;

    fn unmask(&mut self)
    //@ requires ready { ready self.old ≡ true × external self.old ≡ false }
    //@ requires enabled { active self.old 5 ≡ true × active self.old 6 ≡ true × active self.old 8 ≡ true × active self.old 10 ≡ true }
    //@ ensures external { external self.new ≡ true }
    //@ ensures stable { (i : ℕ) → active self.new i ≡ active self.old i }
    ;
}
