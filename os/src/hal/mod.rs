//@ #![dialect(Rust)]
pub mod sync;
pub mod walk;
pub mod fs;
pub mod gpu;
pub mod fifo;
pub mod timer;
pub mod trap;
pub mod net;
pub mod interrupt;
pub mod block;

/// One boot hart. Each operation returns only after the named setup has succeeded.
pub trait Platform {
    //@ ghost next: { Self → ℕ };
    //@ ghost limit: { Self → ℕ };
    // An arbitrary address and its byte during BSS clearing. After init_log
    // normal accesses to globals may change the BSS again.
    //@ ghost watch: { Self → ℕ };
    //@ ghost byte: { Self → ℕ };
    //@ ghost phase: { Self → ℕ };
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
    ;

    fn read_dtb(&mut self)
    //@ requires order { phase self.old ≡ specs.cold }
    //@ requires cleared { next self.old ≡ limit self.old }
    //@ ensures order { phase self.new ≡ specs.dtb }
    ;

    fn activate_memory(&mut self)
    //@ requires order { phase self.old ≡ specs.dtb }
    //@ ensures order { phase self.new ≡ specs.memory }
    ;

    fn init_uart(&mut self)
    //@ requires order { phase self.old ≡ specs.memory }
    //@ ensures order { phase self.new ≡ specs.uart }
    ;

    fn init_log(&mut self)
    //@ requires order { phase self.old ≡ specs.uart }
    //@ ensures order { phase self.new ≡ specs.logging }
    ;

    fn init_gpu(&mut self)
    //@ requires order { phase self.old ≡ specs.logging }
    //@ ensures order { phase self.new ≡ specs.graphics }
    ;

    fn init_keyboard(&mut self)
    //@ requires order { phase self.old ≡ specs.graphics }
    //@ ensures order { phase self.new ≡ specs.keyboard }
    ;

    fn init_mouse(&mut self)
    //@ requires order { phase self.old ≡ specs.keyboard }
    //@ ensures order { phase self.new ≡ specs.mouse }
    ;

    fn init_trap(&mut self)
    //@ requires order { phase self.old ≡ specs.mouse }
    //@ ensures order { phase self.new ≡ specs.trap_ready }
    ;

    fn enable_timer(&mut self)
    //@ requires order { phase self.old ≡ specs.trap_ready }
    //@ ensures order { phase self.new ≡ specs.timer_enabled }
    ;

    fn arm_timer(&mut self)
    //@ requires order { phase self.old ≡ specs.timer_enabled }
    //@ ensures order { phase self.new ≡ specs.armed }
    ;

    fn init_plic(&mut self)
    //@ requires order { phase self.old ≡ specs.armed }
    //@ ensures order { phase self.new ≡ specs.plic }
    ;

    fn mount(&mut self)
    //@ requires order { phase self.old ≡ specs.plic }
    //@ ensures order { phase self.new ≡ specs.mounted }
    ;

    fn create_init(&mut self)
    //@ requires order { phase self.old ≡ specs.mounted }
    //@ ensures order { phase self.new ≡ specs.init_ready }
    ;

    fn enable_async(&mut self)
    //@ requires order { phase self.old ≡ specs.init_ready }
    //@ ensures order { phase self.new ≡ specs.runnable }
    ;
}
