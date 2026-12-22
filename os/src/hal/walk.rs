//@ #![dialect(Rust)]
//! Physical page-table words visible through the kernel's direct map.

/// The root and reachable non-leaf frames supplied by this port must be
/// resident page tables. Keep the snapshot stable throughout each query.
pub trait PhysMem {
    //@ ghost words: { Self → specs.walk.Words };

    fn read_pte(&self, page: u64, index: u64) -> u64
//@ requires slot { index < 512 }
    //@ ensures word { result ≡ words self.now page index }
    ;
}

/// One arbitrary observed physical byte, plus samples for a load elsewhere
/// and the time source. The direct map must remain valid across the transfer.
pub trait UserBytes {
    //@ ghost watch: { Self → ℕ };
    //@ ghost byte: { Self → ℕ };
    //@ ghost other: { Self → ℕ };
    //@ ghost micros: { Self → ℕ };

    fn read_user_byte(&self, pa: u64) -> u8
//@ requires physical { pa < 2 ^ 56 }
    //@ ensures read { result ≡ cond (eqb pa (watch self.now)) (byte self.now) (other self.now) }
    ;

    fn write_user_byte(&mut self, pa: u64, value: u8)
    //@ requires physical { pa < 2 ^ 56 }
    //@ ensures fixed { watch self.new ≡ watch self.old }
    //@ ensures store { byte self.new ≡ cond (eqb pa (watch self.old)) value (byte self.old) }
    ;

    fn sample_us(&self) -> u64
//@ ensures sample { result ≡ micros self.now }
    ;

    /// Copy one contiguous piece of two little-endian words (time or exit status).
    fn copy_le(&mut self, dst: u64, off: u64, len: u64, sec: u64, usec: u64)
    //@ requires range { dst < 2 ^ 56 × off + len ≤ 16 × 0 < len }
    //@ ensures fixed { watch self.new ≡ watch self.old }
    //@ ensures copy { byte self.new ≡ specs.walk.copy dst off len sec usec (watch self.old) (byte self.old) }
    ;
}

/// The stream observes a byte offset and records its physical source. The
/// board only needs to borrow one validated, page-local slice at a time.
pub trait Output {
    //@ ghost count: { Self → ℕ };
    //@ ghost watch: { Self → ℕ };
    //@ ghost source: { Self → ℕ };

    fn fragment(&mut self, pa: u64, n: u64)
    //@ requires page { pa < 2 ^ 56 × 0 < n × pa % 4096 + n ≤ 4096 }
    //@ requires room { count self.old + n < 2 ^ 64 }
    //@ ensures advance { count self.new ≡ count self.old + n }
    //@ ensures fixed { watch self.new ≡ watch self.old }
    //@ ensures byte {
    //@     source self.new ≡ specs.walk.emitted (count self.old) pa n (watch self.old) (source self.old)
    //@ }
    ;
}
