//@ #![dialect(Rust)]
/// The platform keeps the GPU allocation alive. A process owns only its PTEs.
pub trait Display {
    //@ ghost base: { Self → ℕ };
    //@ ghost bytes: { Self → ℕ };
    //@ ghost mapped: { Self → Bool };
    //@ ghost user: { Self → ℕ };
    //@ ghost stop: { Self → ℕ };
    //@ ghost offset: { Self → ℕ };
    //@ ghost flags: { Self → ℕ };
    //@ ghost dirty: { Self → Bool };

    fn framebuffer(&self) -> (u64, u64)
    //@ ensures area { result ≡ (base self.now, bytes self.now) }
    ;

    fn map(&mut self, start: u64, end: u64, delta: u64, perm: u8)
    //@ requires free { mapped self.old ≡ false }
    //@ requires owned { specs.gpu.Valid (base self.old) (bytes self.old) }
    //@ requires linear { start ≡ 0x10000000 × end ≡ start + bytes self.old × start + delta * 4096 ≡ base self.old }
    //@ requires permission { perm ≡ 22 }
    //@ ensures pages { mapped self.new ≡ true × user self.new ≡ start × stop self.new ≡ end × offset self.new ≡ delta × flags self.new ≡ perm }
    //@ ensures stable { base self.new ≡ base self.old × bytes self.new ≡ bytes self.old }
    ;

    fn flush(&mut self)
    //@ ensures sent { dirty self.new ≡ false }
    //@ ensures same { base self.new ≡ base self.old × bytes self.new ≡ bytes self.old × mapped self.new ≡ mapped self.old }
    ;
}
