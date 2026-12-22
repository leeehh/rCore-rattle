//@ #![dialect(Rust)]
//! One serialized VirtIO queue, an exclusive sector buffer and a device.
//! The adapter keeps the three DMA pages reserved for the whole boot.

pub trait Queue {
    //@ ghost sample: { Self → specs.device.Sample };
    //@ ghost other: { Self → ℕ };

    fn inspect(&self) -> (u64, bool)
//@ ensures blocks { result.0 ≡ (sample self.now).capacity }
    //@ ensures idle { (result.1 ≡ true) ↔ ((sample self.now).stage ≡ 0) }
    ;

    /// The controller gets read access to the header and write access
    /// to status. Only IN gives it write access to the data buffer.
    fn submit(&mut self, sector: u64, writing: bool, flags: u16)
    //@ requires idle { (sample self.old).stage ≡ 0 }
    //@ requires range { sector < (sample self.old).capacity }
    //@ requires direction { flags ≡ cond writing 1 3 }
    //@ ensures pending { sample self.new ≡ specs.device.post (sample self.old) sector writing }
    ;

    /// Wait for the posted descriptor chain and successful status.
    /// Device progress and transport correctness are board assumptions.
    fn wait(&mut self)
    //@ requires pending { (sample self.old).stage ≡ 1 }
    //@ ensures effect { sample self.new ≡ specs.device.finish (sample self.old) (other self.old) }
    ;

    /// Return read data to the owner only once the device is done.
    fn consume(&mut self)
    //@ requires complete { (sample self.old).stage ≡ 2 }
    //@ ensures done { sample self.new ≡ specs.device.consume (sample self.old) }
    ;
}
