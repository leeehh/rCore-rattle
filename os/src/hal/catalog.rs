//@ #![dialect(Rust)]
//! One name in the linker directory and the calling process's physical memory.
pub trait Name {
    //@ ghost file: { Self → ℕ → ℕ };
    //@ ghost ram: { Self → ℕ → ℕ };
    //@ ghost size: { Self → ℕ };

    /// Number of bytes including the trailing zero.
    fn length(&self) -> u64
//@ ensures exact { result ≡ size self.now }
    //@ ensures terminator { 0 < result }
    ;

    fn expected(&self, i: u64) -> u8
//@ requires inside { i < size self.now }
    //@ ensures byte { result ≡ file self.now i }
    ;

    fn load(&self, pa: u64) -> u8
//@ requires address { pa < 2 ^ 56 }
    //@ ensures byte { result ≡ ram self.now pa }
    ;
}
