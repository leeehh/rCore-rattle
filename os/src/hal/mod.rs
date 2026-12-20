//@ #![dialect(Rust)]
//! The calls that cross from the kernel to the board. Ghost observations live
//! only in Rattle. The RV64 implementation does not keep a duplicate boot log.

/// The board formats these linker ranges at their respective log levels.
pub enum Section {
    Text,
    Rodata,
    Data,
    Stack,
    Bss,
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

    fn greet(&mut self)
    //@ requires ready { phase self.old ≡ specs.ready }
    //@ ensures greeted { phase self.new ≡ specs.printing }
    //@ ensures levels { pending self.new ≡ pending self.old }
    ;

    fn log(&mut self, section: Section)
    //@ requires greeted { phase self.old ≡ specs.printing }
    //@ requires remaining { 0 < pending self.old }
    //@ requires order { specs.level section ≡ pending self.old }
    //@ ensures progress { pending self.new + 1 ≡ pending self.old }
    //@ ensures greeted { phase self.new ≡ specs.printing }
    ;

    fn report_panic(&mut self)
    //@ requires first { phase self.old ≡ specs.cold }
    //@ ensures reported { phase self.new ≡ specs.panicked }
    ;

    /// Submit the final command. The device may stop the machine immediately.
    fn request_exit(&mut self, command: u32)
    //@ requires complete { (phase self.old ≡ specs.printing) ⊎ (phase self.old ≡ specs.panicked) }
    //@ requires drained { phase self.old ≡ specs.printing → pending self.old ≡ 0 }
    //@ requires success { phase self.old ≡ specs.printing → command ≡ 0x5555 }
    //@ requires failure { phase self.old ≡ specs.panicked → command ≡ 0x1_3333 }
    //@ ensures sent { phase self.new ≡ specs.sent }
    //@ ensures command { status self.new ≡ command }
    ;
}
