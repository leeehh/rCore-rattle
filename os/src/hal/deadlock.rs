//@ #![dialect(Rust)]
//! Scratch storage for one deadlock scan. The live ledger is read-only.

pub trait Scratch {
    //@ ghost snap: { Self → specs.deadlock.Snapshot };

    fn rows(&self) -> u64
//@ ensures count { result ≡ (snap self.now).rows }
    ;

    /// Return the finish bit, pending bit and availability of the requested unit.
    fn inspect(&self, i: u64) -> (bool, bool, bool)
//@ requires row { i < (snap self.now).rows }
    //@ ensures done { result.0 ≡ (snap self.now).done i }
    //@ ensures pending { result.1 ≡ ((snap self.now).need i).0 }
    //@ ensures unit { result.1 ≡ true → (result.2 ≡ true ↔ 0 < (snap self.now).work ((snap self.now).need i).1) }
    ;

    /// Return one row's allocations to scratch work and mark the row as done.
    fn finish(&mut self, i: u64)
    //@ requires eligible { specs.deadlock.Ready (snap self.old) i }
    //@ ensures update { snap self.new ≡ specs.deadlock.finish (snap self.old) i }
    ;
}
