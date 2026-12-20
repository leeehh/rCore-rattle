//@ #![dialect(Rust)]
//! One immutable application image and exclusive access to its load window.

/// Observe one arbitrary address. For addresses in the image prefix, source
/// denotes the original byte at the same offset in the embedded application.
pub trait Window {
    //@ ghost watch: { Self → ℕ };
    //@ ghost byte: { Self → ℕ };
    //@ ghost source: { Self → ℕ };
    //@ ghost size: { Self → ℕ };
    //@ ghost cleared: { Self → ℕ };
    //@ ghost copied: { Self → ℕ };
    //@ ghost fenced: { Self → Bool };

    /// Clear the next byte in the destination.
    fn clear_byte(&mut self, offset: u64)
    //@ requires position { offset ≡ cleared self.old }
    //@ requires inside { offset < 0x20000 }
    //@ requires before_copy { copied self.old ≡ 0 × fenced self.old ≡ false }
    //@ ensures observer { watch self.new ≡ watch self.old }
    //@ ensures store { byte self.new ≡ cond (eqb (0x80400000 + offset) (watch self.old)) 0 (byte self.old) }
    //@ ensures image { source self.new ≡ source self.old × size self.new ≡ size self.old }
    //@ ensures advance { cleared self.new ≡ offset + 1 }
    //@ ensures before_copy { copied self.new ≡ 0 × fenced self.new ≡ false }
    ;

    /// Read the next byte of the image.
    fn read_byte(&self, offset: u64) -> u8
//@ requires position { offset ≡ copied self.now }
    //@ requires inside { offset < size self.now }
    //@ requires copying { cleared self.now ≡ 0x20000 × fenced self.now ≡ false }
    //@ ensures image { watch self.now ≡ 0x80400000 + offset → result ≡ source self.now }
    ;

    /// Write one byte of the image.
    fn write_byte(&mut self, offset: u64, value: u8)
    //@ requires position { offset ≡ copied self.old }
    //@ requires inside { offset < size self.old × size self.old ≤ 0x20000 }
    //@ requires copying { cleared self.old ≡ 0x20000 × fenced self.old ≡ false }
    //@ ensures observer { watch self.new ≡ watch self.old }
    //@ ensures store { byte self.new ≡ cond (eqb (0x80400000 + offset) (watch self.old)) value (byte self.old) }
    //@ ensures image { source self.new ≡ source self.old × size self.new ≡ size self.old }
    //@ ensures advance { copied self.new ≡ offset + 1 }
    //@ ensures copying { cleared self.new ≡ 0x20000 × fenced self.new ≡ false }
    ;

    /// Synchronize subsequent instruction fetches with all preceding stores.
    fn fence_i(&mut self)
    //@ requires zeroed { cleared self.old ≡ 0x20000 }
    //@ requires complete { copied self.old ≡ size self.old }
    //@ requires first { fenced self.old ≡ false }
    //@ ensures observer { watch self.new ≡ watch self.old × byte self.new ≡ byte self.old }
    //@ ensures image { source self.new ≡ source self.old × size self.new ≡ size self.old }
    //@ ensures complete { cleared self.new ≡ 0x20000 × copied self.new ≡ size self.old }
    //@ ensures synced { fenced self.new ≡ true }
    ;
}
