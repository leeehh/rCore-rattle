//@ #![dialect(Rust)]
//! An exclusive destination page, disjoint from the immutable ELF payload.
//! The observer can select any byte, including one outside this page.

pub trait Page {
    //@ ghost size: { Self → ℕ };
    //@ ghost watch: { Self → ℕ };
    //@ ghost source: { Self → ℕ };
    //@ ghost byte: { Self → ℕ };

    fn read(&self, offset: u64) -> u8
//@ requires file { offset < size self.now }
    //@ ensures sample { offset ≡ watch self.now → result ≡ source self.now }
    ;

    fn write(&mut self, offset: u64, value: u8)
    //@ requires page { offset < 4096 }
    //@ ensures store { byte self.new ≡ cond (eqb offset (watch self.old)) value (byte self.old) }
    //@ ensures stable { watch self.new ≡ watch self.old × size self.new ≡ size self.old × source self.new ≡ source self.old }
    ;
}
