//@ #![dialect(Rust)]
//! The caller's immutable RAM and the two private pages in the staged image.

/// Stable contents of the old address space for all passes over argv.
pub trait Source {
    //@ ghost ram: { Self → ℕ → ℕ };
    fn load(&self, pa: u64) -> u8
//@ requires physical { pa < 2 ^ 56 }
    //@ ensures loaded { result ≡ ram self.now pa }
    ;
}

/// The inactive image owns both stack pages throughout construction.
pub trait Stack {
    //@ ghost watch: { Self → ℕ };
    //@ ghost byte: { Self → ℕ };
    // Last pointer store at this exact offset, independent of byte writes.
    //@ ghost pointer_value: { Self → ℕ };

    fn put(&mut self, offset: u64, value: u8)
    //@ requires room { offset < 8192 }
    //@ ensures fixed { watch self.new ≡ watch self.old }
    //@ ensures history { pointer_value self.new ≡ pointer_value self.old }
    //@ ensures stored { byte self.new ≡ cond (eqb (watch self.old) offset) value (byte self.old) }
    ;

    fn pointer(&mut self, offset: u64, value: u64)
    //@ requires slot { offset ≤ 8184 × offset % 8 ≡ 0 }
    //@ ensures fixed { watch self.new ≡ watch self.old }
    //@ ensures history { pointer_value self.new ≡ cond (eqb (watch self.old) offset) value (pointer_value self.old) }
    //@ ensures stored { byte self.new ≡ specs.walk.copy offset 0 8 value 0 (watch self.old) (byte self.old) }
    ;
}
