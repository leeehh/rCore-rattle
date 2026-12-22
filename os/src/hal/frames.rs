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
    // Live page claims of this operation only, including a staged page.
    //@ ghost live: { Self → ℕ };
    //@ ghost staged: { Self → Bool };
    //@ ghost watch: { Self → ℕ };
    //@ ghost flags: { Self → ℕ };
    //@ ghost tables: { Self → ℕ };

    /// Reserve data before touching the page table.
    fn reserve(&mut self, vpn: u64) -> bool
//@ requires next { cursor self.old ≡ vpn × staged self.old ≡ false }
    //@ requires available { live self.old ≤ vpn × vpn < 0x8000000 }
    //@ ensures state { cursor self.new ≡ vpn × staged self.new ≡ result }
    //@ ensures claimed { live self.new ≡ live self.old + cond result 1 0 }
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
    //@ ensures held { live self.new ≡ live self.old }
    //@ ensures growth { tables self.old ≤ tables self.new × tables self.new ≤ tables self.old + cond result 2 1 }
    ;

    /// Return a staged data frame when a page-table allocation failed.
    fn cancel(&mut self, vpn: u64)
    //@ requires pending { cursor self.old ≡ vpn × staged self.old ≡ true × 0 < live self.old }
    //@ ensures state { cursor self.new ≡ vpn × staged self.new ≡ false × live self.new + 1 ≡ live self.old }
    //@ ensures keep { watch self.new ≡ watch self.old × flags self.new ≡ flags self.old × tables self.new ≡ tables self.old }
    ;

    /// Revoke the PTE first. The storage adapter cannot release a live leaf.
    fn clear_leaf(&mut self, vpn: u64)
    //@ requires held { staged self.old ≡ false × 0 < live self.old }
    //@ ensures count { live self.new ≡ live self.old }
    //@ ensures state { cursor self.new ≡ vpn × staged self.new ≡ true }
    //@ ensures stable { watch self.new ≡ watch self.old × tables self.new ≡ tables self.old }
    //@ ensures cleared { flags self.new ≡ cond (eqb vpn (watch self.old)) 0 (flags self.old) }
    ;

    fn release(&mut self, vpn: u64)
    //@ requires next { cursor self.old ≡ vpn × staged self.old ≡ true × vpn < 0x8000000 }
    //@ requires held { 0 < live self.old }
    //@ ensures released { live self.new + 1 ≡ live self.old }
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

/// Two disjoint address spaces during fork. The observer follows one
/// arbitrary byte offset of one arbitrary VPN in the two images.
pub trait Copies {
    //@ ghost watch: { Self → ℕ };
    //@ ghost src: { Self → ℕ };
    //@ ghost dst: { Self → ℕ };
    //@ ghost source: { Self → ℕ };
    //@ ghost byte: { Self → ℕ };

    fn frames(&self, vpn: u64) -> (u64, u64)
//@ requires range { vpn < 0x8000000 }
    //@ ensures pair { vpn ≡ watch self.now → result.0 ≡ src self.now × result.1 ≡ dst self.now }
    ;

    /// One page transfer between distinct frames at the same virtual slot.
    fn copy(&mut self, vpn: u64, from: u64, to: u64)
    //@ requires range { vpn < 0x8000000 }
    //@ requires pair { vpn ≡ watch self.old → from ≡ src self.old × to ≡ dst self.old }
    //@ requires disjoint { from ≡ to → ⊥ }
    //@ ensures stable { watch self.new ≡ watch self.old × src self.new ≡ src self.old × dst self.new ≡ dst self.old }
    //@ ensures immutable { source self.new ≡ source self.old }
    //@ ensures write { byte self.new ≡ cond (eqb vpn (watch self.old)) (source self.old) (byte self.old) }
    ;
}
