//@ #![dialect(Rust)]
//! Physical page-table words visible through the kernel's direct map.

/// The root and reachable non-leaf frames supplied by this port must be
/// resident page tables. Keep the snapshot stable throughout each query.
pub trait PhysMem {
    //@ ghost words: { Self → specs.walk.Words };

    fn read_pte(&self, page: u64, index: u64) -> u64
    //@ requires physical { page < 2 ^ 44 }
    //@ requires slot { index < 512 }
    //@ ensures word { result ≡ words self.now page index }
    ;
}
