//@ #![dialect(Rust)]
//! The calls that cross from the kernel to the board. Ghost observations live
//! only in Rattle. The RV64 implementation does not keep a duplicate boot log.

pub mod elf;
pub mod frames;
pub mod timer;
pub mod walk;

/// Linker symbols in lower, upper order for every region.
pub struct Layout {
    pub text: (u64, u64),
    pub rodata: (u64, u64),
    pub data: (u64, u64),
    pub stack: (u64, u64),
    pub bss: (u64, u64),
}

/// One port is used for normal boot. A panic has a fresh reporting port.
/// In the cold phase, pending is the selected log threshold. After the
/// greeting it is the next level owed, counting down to zero.
pub trait Platform {
    //@ ghost next: { Self → ℕ };
    //@ ghost limit: { Self → ℕ };
    // An arbitrary address and its byte during BSS clearing. After init_log
    // normal accesses to globals may change the BSS again.
    //@ ghost watch: { Self → ℕ };
    //@ ghost byte: { Self → ℕ };
    //@ ghost phase: { Self → ℕ };
    //@ ghost pending: { Self → ℕ };
    //@ ghost symbols: { Self → specs.Layout };
    //@ ghost vector: { Self → ℕ };
    //@ ghost status: { Self → ℕ };

    fn write(&mut self, address: u64, value: u8)
    //@ requires cold { phase self.old ≡ specs.cold }
    //@ requires at_cursor { address ≡ next self.old }
    //@ requires inside { address < limit self.old }
    //@ requires zero { value ≡ 0 }
    //@ ensures observer { watch self.new ≡ watch self.old }
    //@ ensures store { byte self.new ≡ cond (eqb address (watch self.old)) value (byte self.old) }
    //@ ensures advance { next self.new ≡ address + 1 }
    //@ ensures same { limit self.new ≡ limit self.old }
    //@ ensures cold { phase self.new ≡ specs.cold }
    //@ ensures config { pending self.new ≡ pending self.old }
    ;

    fn init_log(&mut self, ceiling: u8)
    //@ requires first { phase self.old ≡ specs.cold }
    //@ requires cleared { next self.old ≡ limit self.old }
    //@ requires config { ceiling ≡ pending self.old }
    //@ ensures ready { phase self.new ≡ specs.ready }
    //@ ensures levels { pending self.new ≡ ceiling }
    ;

    fn layout(&self) -> Layout
//@ requires initialized { phase self.now ≡ specs.printing }
    //@ ensures addresses { result ≡ symbols self.now }
    ;

    /// Submit one format string and its arguments to the console.
    fn print(&mut self, args: crate::Arguments<'_>)
    //@ requires state { (phase self.old ≡ specs.ready) ⊎ (phase self.old ≡ specs.printing) }
    //@ requires active { phase self.old ≡ specs.printing → 0 < pending self.old }
    //@ requires message { args.fmt.bytes.now ≡ specs.message (phase self.old) (pending self.old) }
    //@ requires count { args.count ≡ specs.count (phase self.old) }
    //@ requires first { phase self.old ≡ specs.printing → args.first ≡ specs.first (symbols self.old) (pending self.old) }
    //@ requires second { phase self.old ≡ specs.printing → args.second ≡ specs.second (symbols self.old) (pending self.old) }
    //@ ensures printing { phase self.new ≡ specs.printing }
    //@ ensures levels { pending self.new ≡ specs.after_line (phase self.old) (pending self.old) }
    //@ ensures layout { symbols self.new ≡ symbols self.old }
    ;

    fn init_heap(&mut self)
    //@ requires logged { phase self.old ≡ specs.printing }
    //@ requires drained { pending self.old ≡ 0 }
    //@ ensures heap { phase self.new ≡ specs.heap_ready }
    ;

    fn activate_kernel(&mut self)
    //@ requires heap { phase self.old ≡ specs.heap_ready }
    //@ ensures mapped { phase self.new ≡ specs.vm_ready }
    ;

    fn init_trap(&mut self)
    //@ requires mapped { phase self.old ≡ specs.vm_ready }
    //@ ensures installed { phase self.new ≡ specs.trap_ready }
    //@ ensures direct { bit_and (vector self.new) 3 ≡ 0 }
    ;

    fn image_count(&mut self) -> u64
//@ requires installed { phase self.old ≡ specs.trap_ready }
    //@ ensures initialized { phase self.new ≡ specs.images_ready }
    //@ ensures bounded { 1 ≤ result × result ≤ 64 }
    //@ ensures direct { vector self.new ≡ vector self.old }
    ;

    fn report_panic(&mut self)
    //@ requires first { phase self.old ≡ specs.cold }
    //@ ensures reported { phase self.new ≡ specs.panicked }
    ;

    /// RV64 never returns. Models return after recording the final command.
    fn request_exit(&mut self, command: u32) -> crate::Exit
//@ requires reported { phase self.old ≡ specs.panicked }
    //@ requires failure { command ≡ 0x5352_5354 }
    //@ ensures sent { phase self.new ≡ specs.sent }
    //@ ensures command { status self.new ≡ command }
    ;
}

/// Building tasks installs kernel stack mappings in the already active root.
/// Commit them on this hart before the first switch can touch a new stack.
pub trait Images {
    //@ ghost total: { Self → ℕ };
    //@ ghost count: { Self → ℕ };
    //@ ghost synced: { Self → Bool };

    fn install(&mut self, id: u64)
    //@ requires next { id ≡ count self.old × id < total self.old }
    //@ ensures append { count self.new ≡ id + 1 × total self.new ≡ total self.old }
    //@ ensures changed { synced self.new ≡ false }
    ;

    fn sync(&mut self)
    //@ requires all { count self.old ≡ total self.old }
    //@ ensures complete { count self.new ≡ total self.old × total self.new ≡ total self.old }
    //@ ensures visible { synced self.new ≡ true }
    ;
}

/// A task-private row borrowed only during dispatch or a trace query.
//@ ghost { from native.List use set };
pub trait Counters {
    //@ ghost counts: { Self → List ℕ };

    fn get_count(&self, id: u64) -> u64
//@ requires range { id < 500 }
    //@ ensures slot { result ≡ specs.syscall.at_id (counts self.now) id }
    ;

    fn put_count(&mut self, id: u64, value: u64)
    //@ requires range { id < 500 }
    //@ ensures store { counts self.new ≡ set (counts self.old) id value }
    ;
}
