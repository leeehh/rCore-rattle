//@ #![dialect(Rust)]
//! Observable slots. Object identity is
//! independent of the slot number. A zero identity denotes an empty slot.

pub trait Table {
    //@ ghost count: { Self → ℕ };
    //@ ghost slots: { Self → ℕ → ℕ };

    fn len(&self) -> u64
//@ ensures size { result ≡ count self.now }
    ;

    fn occupied(&self, index: u64) -> bool
//@ requires inside { index < count self.now }
    //@ ensures state { (result ≡ false) ↔ (slots self.now index ≡ 0) }
    ;
}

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
