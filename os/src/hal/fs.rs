//@ #![dialect(Rust)]
//! Observable slots and checked user-memory transfers. Object identity is
//! independent of the slot number. A zero identity denotes an empty slot.

pub trait Table {
    //@ ghost count: { Self → ℕ };
    //@ ghost slots: { Self → ℕ → ℕ };
    //@ ghost pending: { Self → ℕ };
    //@ ghost queued: { Self → ℕ };

    fn len(&self) -> u64
//@ ensures size { result ≡ count self.now }
    ;

    fn occupied(&self, index: u64) -> bool
//@ requires inside { index < count self.now }
    //@ ensures state { (result ≡ false) ↔ (slots self.now index ≡ 0) }
    ;

    fn install(&mut self, index: u64)
    //@ requires space { index < 0xffff_ffff_ffff_ffff × index ≤ count self.old }
    //@ requires free { index < count self.old → slots self.old index ≡ 0 }
    //@ requires fresh { 0 < pending self.old }
    //@ ensures size { count self.new ≡ cond (eqb index (count self.old)) (index + 1) (count self.old) }
    //@ ensures stored { slots self.new index ≡ pending self.old }
    //@ ensures next { pending self.new ≡ queued self.old }
    //@ ensures rest { (i : ℕ) → i < count self.old → (i ≡ index → ⊥) → slots self.new i ≡ slots self.old i }
    ;

    fn remove(&mut self, index: u64)
    //@ requires inside { index < count self.old }
    //@ requires live { slots self.old index ≡ 0 → ⊥ }
    //@ ensures size { count self.new ≡ count self.old }
    //@ ensures rest { (i : ℕ) → i < count self.old → slots self.new i ≡ cond (eqb index i) 0 (slots self.old i) }
    ;

    fn clear(&mut self)
    //@ ensures empty { count self.new ≡ 0 }
    ;
}

/// Fork borrows its parent's table and builds a fresh vector slot by slot.
pub trait CloneTable {
    //@ ghost count: { Self → ℕ };
    //@ ghost built: { Self → ℕ };
    //@ ghost source: { Self → ℕ → ℕ };
    //@ ghost target: { Self → ℕ → ℕ };

    fn len(&self) -> u64
//@ ensures size { result ≡ count self.now }
    ;

    fn append(&mut self, index: u64)
    //@ requires next { index ≡ built self.old × index < count self.old }
    //@ ensures stable { count self.new ≡ count self.old × source self.new ≡ source self.old }
    //@ ensures step { built self.new ≡ index + 1 × target self.new index ≡ source self.old index }
    //@ ensures prefix { (i : ℕ) → i < index → target self.new i ≡ target self.old i }
    ;
}

/// A bounded filename sink and immutable physical RAM snapshot.
pub trait Path {
    //@ ghost ram: { Self → ℕ → ℕ };
    //@ ghost file: { Self → ℕ → ℕ };

    fn load(&self, pa: u64) -> u8
//@ requires valid { pa < 2 ^ 56 }
    //@ ensures byte { result ≡ ram self.now pa }
    ;

    fn put(&mut self, index: u64, byte: u8)
    //@ requires inside { index < 27 }
    //@ ensures stable { ram self.new ≡ ram self.old }
    //@ ensures byte { file self.new index ≡ byte }
    //@ ensures rest { (i : ℕ) → i < index → file self.new i ≡ file self.old i }
    ;
}

/// Byte storage behind a pipe. Logical positions and the selected slot
/// belong to the shared algorithm. The port only accesses a physical cell.
pub trait Cells {
    //@ ghost array: { Self → ℕ → ℕ };

    fn get(&self, index: u64) -> u8
    //@ requires inside { index < 32 }
    //@ ensures byte { result ≡ array self.now index }
    ;

    fn set(&mut self, index: u64, byte: u8)
    //@ requires inside { index < 32 }
    //@ ensures effect { (i : ℕ) → i < 32 → array self.new i ≡ cond (eqb index i) byte (array self.old i) }
    ;
}
