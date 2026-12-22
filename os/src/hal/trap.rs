//@ #![dialect(Rust)]
//! Effects of one handler invocation. The stage is local to this trap.

pub trait Interrupts {
    //@ ghost stage: { Self → ℕ };

    fn rearm(&mut self)
    //@ requires initial { stage self.old ≡ 0 }
    //@ ensures requested { stage self.new ≡ 1 }
    ;

    fn wake_expired(&mut self)
    //@ requires programmed { stage self.old ≡ 1 }
    //@ ensures drained { stage self.new ≡ 2 }
    ;

    fn preempt(&mut self)
    //@ requires drained { stage self.old ≡ 2 }
    //@ ensures yielded { stage self.new ≡ 3 }
    ;

    fn external(&mut self)
    //@ requires initial { stage self.old ≡ 0 }
    //@ ensures handled { stage self.new ≡ 4 }
    ;
}

/// The saved user register file, before any change of image by exec.
pub trait UserFrame {
    //@ ghost reg: { Self → ℕ → ℕ };
    //@ ghost pc: { Self → ℕ };

    fn read_reg(&self, slot: usize) -> usize
    //@ requires index { slot < 32 }
    //@ ensures word { result ≡ reg self.now slot }
    ;

    fn read_pc(&self) -> u64
    //@ ensures address { result ≡ pc self.now }
    ;

    fn write_pc(&mut self, value: u64)
    //@ ensures address { pc self.new ≡ value }
    //@ ensures stable { reg self.new ≡ reg self.old }
    ;
}
