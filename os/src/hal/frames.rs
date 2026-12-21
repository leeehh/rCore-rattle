//@ #![dialect(Rust)]
//! One byte or one page per operation. All ranges are half-open.

/// Exclusive access to a fresh frame, observed at an arbitrary offset.
pub trait Fresh {
    //@ ghost watch: { Self → ℕ };
    //@ ghost byte: { Self → ℕ };
    fn clear_byte(&mut self, offset: u64)
    //@ requires inside { offset < 4096 }
    //@ ensures stable { watch self.new ≡ watch self.old }
    //@ ensures clear { byte self.new ≡ cond (eqb offset (watch self.old)) 0 (byte self.old) }
    ;
}

/// The cursor indexes the first unchanged leaf. While staged, a reserved
/// frame awaits installation, or a cleared leaf awaits release.
pub trait Pages {
    //@ ghost cursor: { Self → ℕ };
    //@ ghost staged: { Self → Bool };
    //@ ghost watch: { Self → ℕ };
    //@ ghost flags: { Self → ℕ };
    //@ ghost tables: { Self → ℕ };

    /// Reserve data before touching the page table.
    fn reserve(&mut self, vpn: u64) -> bool
//@ requires next { cursor self.old ≡ vpn × staged self.old ≡ false }
    //@ ensures state { cursor self.new ≡ vpn × staged self.new ≡ result }
    //@ ensures keep { watch self.new ≡ watch self.old × flags self.new ≡ flags self.old × tables self.new ≡ tables self.old }
    ;

    /// A failed leaf install retains the staged data and at most one
    /// newly allocated intermediate page on a three-level Sv39 walk.
    fn install(&mut self, vpn: u64, flags_with_v: u8) -> bool
//@ requires next { cursor self.old ≡ vpn × staged self.old ≡ true × vpn < 0x8000000 }
    //@ requires count { tables self.old ≤ 2 * vpn }
    //@ ensures state { cursor self.new ≡ cond result (vpn + 1) vpn × staged self.new ≡ cond result false true }
    //@ ensures stable { watch self.new ≡ watch self.old }
    //@ ensures store { flags self.new ≡ cond (result && eqb vpn (watch self.old)) flags_with_v (flags self.old) }
    //@ ensures growth { tables self.old ≤ tables self.new × tables self.new ≤ tables self.old + cond result 2 1 }
    ;

    /// Revoke the PTE first. The storage adapter cannot release a live leaf.
    fn clear_leaf(&mut self, vpn: u64)
    //@ requires next { cursor self.old ≡ vpn × staged self.old ≡ false }
    //@ ensures state { cursor self.new ≡ vpn × staged self.new ≡ true }
    //@ ensures stable { watch self.new ≡ watch self.old × tables self.new ≡ tables self.old }
    //@ ensures cleared { flags self.new ≡ cond (eqb vpn (watch self.old)) 0 (flags self.old) }
    ;

    fn release(&mut self, vpn: u64)
    //@ requires next { cursor self.old ≡ vpn × staged self.old ≡ true × vpn < 0x8000000 }
    //@ requires cleared { vpn ≡ watch self.old → flags self.old ≡ 0 }
    //@ ensures state { cursor self.new ≡ vpn + 1 × staged self.new ≡ false }
    //@ ensures keep { watch self.new ≡ watch self.old × flags self.new ≡ flags self.old × tables self.new ≡ tables self.old }
    ;
}

/// Read-only leaf inspection. Missing intermediate tables count as absent.
pub trait LeafView {
    //@ ghost present: { Self → ℕ → Bool };
    fn valid(&self, vpn: u64) -> bool
//@ requires in_range { vpn < 0x8000000 }
    //@ ensures exact { result ≡ present self.now vpn }
    ;
}
