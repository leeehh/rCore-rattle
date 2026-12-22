//@ #![dialect(Rust)]
//! An immutable view during a socket or listener table scan.
pub trait Rows {
    //@ ghost count: { Self → ℕ };
    //@ ghost cells: { Self → ℕ → specs.net.Key };

    fn length(&self) -> u64
    //@ ensures size { result ≡ count self.now }
    ;

    fn row(&self, index: u64) -> (u8, u32, u16, u16)
    //@ requires valid { index < count self.now }
    //@ ensures key { result ≡ cells self.now index }
    ;
}
