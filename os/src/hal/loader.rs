//@ #![dialect(Rust)]
//! Read-only application images and exclusive access to their load windows.

/// Observe one arbitrary address. For addresses in the image prefix, source
/// denotes the original byte at the same offset in the embedded application.
pub trait Window {
    //@ ghost watch: { Self → ℕ };
    //@ ghost byte: { Self → ℕ };
    //@ ghost source: { Self → ℕ };
    //@ ghost size: { Self → ℕ };
    //@ ghost cleared: { Self → ℕ };
    //@ ghost copied: { Self → ℕ };
    //@ ghost base: { Self → ℕ };

    /// Clear the next byte in the destination.
    fn clear_byte(&mut self, offset: u64)
    //@ requires position { offset ≡ cleared self.old × base self.old ≤ 0x805e0000 }
    //@ requires inside { offset < 0x20000 }
    //@ requires before_copy { copied self.old ≡ 0 }
    //@ ensures base_addr { base self.new ≡ base self.old }
    //@ ensures observer { watch self.new ≡ watch self.old }
    //@ ensures store { byte self.new ≡ cond (eqb (base self.old + offset) (watch self.old)) 0 (byte self.old) }
    //@ ensures image { source self.new ≡ source self.old × size self.new ≡ size self.old }
    //@ ensures advance { cleared self.new ≡ offset + 1 }
    //@ ensures before_copy { copied self.new ≡ 0 }
    ;

    /// Read the next byte of the image.
    fn read_byte(&self, offset: u64) -> u8
//@ requires position { offset ≡ copied self.now }
    //@ requires inside { offset < size self.now }
    //@ requires copying { cleared self.now ≡ 0x20000 }
    //@ ensures image { watch self.now ≡ base self.now + offset → result ≡ source self.now }
    ;

    /// Write one byte of the image.
    fn write_byte(&mut self, offset: u64, value: u8)
    //@ requires position { offset ≡ copied self.old × base self.old ≤ 0x805e0000 }
    //@ requires inside { offset < size self.old × size self.old ≤ 0x20000 }
    //@ requires copying { cleared self.old ≡ 0x20000 }
    //@ ensures base_addr { base self.new ≡ base self.old }
    //@ ensures observer { watch self.new ≡ watch self.old }
    //@ ensures store { byte self.new ≡ cond (eqb (base self.old + offset) (watch self.old)) value (byte self.old) }
    //@ ensures image { source self.new ≡ source self.old × size self.new ≡ size self.old }
    //@ ensures advance { copied self.new ≡ offset + 1 }
    //@ ensures copying { cleared self.new ≡ 0x20000 }
    ;
}

/// All applications share one address space and one instruction fence.
pub trait Images {
    //@ ghost total: { Self → ℕ };
    //@ ghost count: { Self → ℕ };
    //@ ghost watch: { Self → ℕ };
    //@ ghost byte: { Self → ℕ };
    //@ ghost target: { Self → ℕ };
    //@ ghost synced: { Self → Bool };

    fn install(&mut self, id: u64, base: u64)
    //@ requires order { id ≡ count self.old × id < total self.old × total self.old ≤ 16 }
    //@ requires place { base ≡ specs.slot id }
    //@ requires open { synced self.old ≡ false }
    //@ ensures view { total self.new ≡ total self.old × watch self.new ≡ watch self.old × target self.new ≡ target self.old }
    //@ ensures advance { count self.new ≡ id + 1 × synced self.new ≡ false }
    //@ ensures store { byte self.new ≡ specs.installed base (base + 0x20000) (watch self.old) (target self.old) (byte self.old) }
    ;

    fn fence_i(&mut self)
    //@ requires complete { count self.old ≡ total self.old }
    //@ requires once { synced self.old ≡ false }
    //@ ensures complete { count self.new ≡ total self.old × total self.new ≡ total self.old }
    //@ ensures view { watch self.new ≡ watch self.old × target self.new ≡ target self.old × byte self.new ≡ byte self.old }
    //@ ensures synced { synced self.new ≡ true }
    ;
}
