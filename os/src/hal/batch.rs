//@ #![dialect(Rust)]
//! An immutable image table and a single application slot.

pub trait Launcher {
    //@ ghost count: { Self → ℕ };
    //@ ghost loads: { Self → ℕ };
    //@ ghost last: { Self → ℕ };
    //@ ghost synced: { Self → Bool };
    //@ ghost pc: { Self → ℕ };
    //@ ghost sp: { Self → ℕ };
    //@ ghost stack: { Self → ℕ };
    //@ ghost sent: { Self → Bool };
    //@ ghost command: { Self → ℕ };

    /// Install exactly the next image and prepare its first user context.
    fn install(&mut self, id: u64)
    //@ requires idle { sent self.old ≡ false }
    //@ requires next { id ≡ loads self.old }
    //@ requires inside { id < count self.old }
    //@ ensures count { count self.new ≡ count self.old }
    //@ ensures advance { loads self.new ≡ id + 1 }
    //@ ensures selected { last self.new ≡ id }
    //@ ensures synced { synced self.new ≡ true }
    //@ ensures frame { pc self.new ≡ 0x80400000 × sp self.new ≡ stack self.old }
    //@ ensures live { sent self.new ≡ false }
    ;

    /// Only exhaustion may request success. The RV64 device never returns.
    fn complete(&mut self, word: u32)
    //@ requires idle { sent self.old ≡ false }
    //@ requires exhausted { loads self.old ≡ count self.old }
    //@ requires success { word ≡ 0x5555 }
    //@ ensures count { count self.new ≡ count self.old }
    //@ ensures unchanged { loads self.new ≡ loads self.old }
    //@ ensures sent { sent self.new ≡ true }
    //@ ensures status { command self.new ≡ 0x5555 }
    ;
}
