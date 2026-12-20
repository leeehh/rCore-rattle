//@ #![dialect(Rust)]

pub trait Port {
    //@ ghost last: { Self → ℕ };

    fn write(&mut self, address: u64)
    //@ requires ordered { last self.old ≤ address }
    //@ ensures written { last self.new ≡ address }
    ;
}

pub struct Cursor {
    pub address: u64,
}

impl Port for Cursor {
    //@ ghost last = { λ it. it.address };

    //@ #[total]
    fn write(&mut self, address: u64) {
        self.address = address;
    }
}
