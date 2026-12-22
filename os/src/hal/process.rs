//@ #![dialect(Rust)]
//! Storage operations for one process transaction on the boot hart.

/// Stable ordered projection of the caller's children.
pub trait Children {
    //@ ghost count: { Self → ℕ };
    //@ ghost entries: { Self → ℕ → ℕ × Bool };
    fn child(&self, index: u64) -> (u64, bool)
//@ requires valid { index < count self.now }
    //@ ensures slot { result ≡ entries self.now index }
    ;
}

/// Publication of an initialized child. Keep it unreachable by the
/// dispatcher until both directions of the parent link are in place.
pub trait Publication {
    //@ ghost linked: { Self → Bool };
    //@ ghost member: { Self → Bool };
    //@ ghost queued: { Self → ℕ };
    fn link(&mut self)
    //@ requires private { linked self.old ≡ false × member self.old ≡ false × queued self.old ≡ 0 }
    //@ ensures linked { linked self.new ≡ true × member self.new ≡ true × queued self.new ≡ 0 }
    ;

    fn enqueue(&mut self)
    //@ requires linked { linked self.old ≡ true × member self.old ≡ true × queued self.old ≡ 0 }
    //@ ensures ready { linked self.new ≡ true × member self.new ≡ true × queued self.new ≡ 1 }
    ;
}

/// A locked exiting task and init. Keep source indices stable until all
/// children have been appended to init and their weak parents changed.
pub trait Departure {
    //@ ghost watch: { Self → ℕ };
    //@ ghost adopted: { Self → Bool };
    //@ ghost phase: { Self → ℕ };
    //@ ghost total: { Self → ℕ };
    //@ ghost appended: { Self → ℕ };
    //@ ghost status: { Self → ℕ };

    fn zombie(&mut self, code: u32)
    //@ requires running { phase self.old ≡ 0 }
    //@ ensures dead { phase self.new ≡ 1 × status self.new ≡ code }
    //@ ensures before { watch self.new ≡ watch self.old × adopted self.new ≡ false }
    //@ ensures start { appended self.new ≡ 0 × total self.new ≡ total self.old }
    ;

    fn adopt(&mut self, index: u64)
    //@ requires cursor { phase self.old ≡ 1 × appended self.old ≡ index × index < total self.old }
    //@ requires fits { index < 0xffffffffffffffff }
    //@ ensures observer { watch self.new ≡ watch self.old }
    //@ ensures parent { adopted self.new ≡ cond (eqb index (watch self.old)) true (adopted self.old) }
    //@ ensures advance { appended self.new ≡ index + 1 × total self.new ≡ total self.old }
    //@ ensures keep { phase self.new ≡ 1 × status self.new ≡ status self.old }
    ;

    fn detach(&mut self)
    //@ requires complete { phase self.old ≡ 1 × appended self.old ≡ total self.old }
    //@ ensures unlinked { phase self.new ≡ 2 × status self.new ≡ status self.old }
    //@ ensures family { watch self.new ≡ watch self.old × adopted self.new ≡ adopted self.old }
    //@ ensures moved { appended self.new ≡ appended self.old }
    ;

    fn recycle(&mut self)
    //@ requires unlinked { phase self.old ≡ 2 }
    //@ ensures revoked { phase self.new ≡ 3 × status self.new ≡ status self.old }
    //@ ensures family { watch self.new ≡ watch self.old × adopted self.new ≡ adopted self.old }
    //@ ensures moved { appended self.new ≡ appended self.old }
    ;
}

/// The chosen zombie stays in the same slot until copyout succeeds.
pub trait Reap {
    //@ ghost writable: { Self → Bool };
    //@ ghost chosen: { Self → ℕ };
    //@ ghost copied: { Self → Bool };
    //@ ghost status: { Self → ℕ };
    //@ ghost gone: { Self → Bool };

    fn write(&mut self, code: u32) -> bool
//@ requires pending { gone self.old ≡ false × copied self.old ≡ false }
    //@ ensures kept { chosen self.new ≡ chosen self.old × gone self.new ≡ false }
    //@ ensures permission { result ≡ writable self.old }
    //@ ensures copied_ok { copied self.new ≡ result × (result ≡ true → status self.new ≡ code) }
    //@ ensures refusal { result ≡ false → self.new ≡ self.old }
    ;

    fn remove(&mut self, index: u64)
    //@ requires once { gone self.old ≡ false × copied self.old ≡ true × chosen self.old ≡ index }
    //@ ensures collected { gone self.new ≡ true × copied self.new ≡ true × status self.new ≡ status self.old }
    ;
}

/// Exclusive TCB and two independent address spaces. The active pair is
/// the root and Trap PPN recorded in the TCB, not the CPU's kernel satp.
/// After the swap, the staged pair identifies the space to be retired.
pub trait Exec {
    //@ ghost phase: { Self → ℕ };
    //@ ghost process_id: { Self → ℕ };
    //@ ghost active: { Self → ℕ × ℕ };
    //@ ghost staged: { Self → ℕ × ℕ };
    //@ ghost heap: { Self → ℕ × ℕ × ℕ };
    //@ ghost user: { Self → ℕ × ℕ × ℕ × ℕ };
    //@ ghost supervisor: { Self → ℕ × ℕ × ℕ };

    fn seed(&mut self, frame: crate::kernel::trap::TrapContext)
    //@ requires loaded { phase self.old ≡ 0 }
    //@ requires private { (active self.old).0 ≢ (staged self.old).0 × (active self.old).1 ≢ (staged self.old).1 }
    //@ requires unprivileged { bit_and frame.sstatus 0x100 ≡ 0 }
    //@ ensures written { phase self.new ≡ 1 × process_id self.new ≡ process_id self.old }
    //@ ensures same { active self.new ≡ active self.old × staged self.new ≡ staged self.old }
    //@ ensures launch { user self.new ≡ (frame.sepc, frame.sp, frame.a0, frame.a1) }
    //@ ensures metadata { supervisor self.new ≡ (frame.kernel_satp, frame.kernel_sp, frame.trap_handler) }
    ;

    fn commit(&mut self, base: u64, bottom: u64, brk: u64)
    //@ requires written { phase self.old ≡ 1 }
    //@ ensures active_new { phase self.new ≡ 2 × process_id self.new ≡ process_id self.old }
    //@ ensures swapped { active self.new ≡ staged self.old × staged self.new ≡ active self.old }
    //@ ensures empty { heap self.new ≡ (base, bottom, brk) }
    //@ ensures same { user self.new ≡ user self.old × supervisor self.new ≡ supervisor self.old }
    ;

    fn retire(&mut self)
    //@ requires committed { phase self.old ≡ 2 }
    //@ requires distinct { (active self.old).0 ≢ (staged self.old).0 × (active self.old).1 ≢ (staged self.old).1 }
    //@ ensures revoked { phase self.new ≡ 3 × process_id self.new ≡ process_id self.old }
    //@ ensures image { active self.new ≡ active self.old × heap self.new ≡ heap self.old }
    //@ ensures same { user self.new ≡ user self.old × supervisor self.new ≡ supervisor self.old }
    ;
}
