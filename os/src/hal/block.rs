//@ #![dialect(Rust)]
//! One transfer keeps its buffer, response and task context alive until
//! completion. A returning switch implies a matching wakeup. Hardware
//! progress, pinning and the contents of successful DMA are HAL premises.

pub trait Request {
    //@ ghost sample: { Self → specs.block.Sample };

    fn synchronous(&mut self) -> bool
    //@ requires locked { (sample self.old).phase ≡ 0 }
    //@ ensures done { sample self.new ≡ specs.block.finish (sample self.old) 5 }
    //@ ensures response { result ≡ (sample self.old).status }
    ;

    fn submit(&mut self) -> u16
    //@ requires locked { (sample self.old).phase ≡ 0 }
    //@ ensures posted { sample self.new ≡ specs.block.phase (sample self.old) 1 }
    //@ ensures selected { result ≡ (sample self.old).token }
    ;

    fn block_on(&mut self, token: u16)
    //@ requires submitted { (sample self.old).phase ≡ 1 }
    //@ requires match_token { token ≡ (sample self.old).token }
    //@ ensures asleep { sample self.new ≡ specs.block.phase (sample self.old) 2 }
    ;

    fn unlock(&mut self)
    //@ requires registered { (sample self.old).phase ≡ 2 }
    //@ ensures unlocked { sample self.new ≡ specs.block.phase (sample self.old) 3 }
    ;

    fn switch(&mut self)
    //@ requires released { (sample self.old).phase ≡ 3 }
    //@ ensures resumed { sample self.new ≡ specs.block.finish (sample self.old) 4 }
    ;

    fn successful(&self) -> bool
    //@ requires resumed { (sample self.now).phase ≡ 4 }
    //@ ensures status { result ≡ (sample self.now).status }
    ;
}

/// The IRQ path holds the device lock throughout popping and signalling.
/// A successful pop recycles a chain. No submit can interleave with signal.
pub trait Used {
    //@ ghost available: { Self → Bool };
    //@ ghost head: { Self → ℕ };
    //@ ghost notifying: { Self → Bool };
    //@ ghost signalled: { Self → ℕ };

    fn pop(&mut self) -> (bool, u16)
    //@ requires clear { notifying self.old ≡ false }
    //@ ensures present { result.0 ≡ available self.old × notifying self.new ≡ result.0 }
    //@ ensures token { result.0 ≡ true → result.1 ≡ head self.old × head self.new ≡ result.1 }
    //@ ensures unchanged { signalled self.new ≡ signalled self.old }
    ;

    fn signal(&mut self, token: u16)
    //@ requires taken { notifying self.old ≡ true }
    //@ requires match_token { token ≡ head self.old }
    //@ ensures delivered { signalled self.new ≡ token × notifying self.new ≡ false }
    ;
}
