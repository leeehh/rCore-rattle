//@ #![dialect(Rust)]
//! Effects of one user syscall. The RV64 adapter may terminate in panic
//! when a user buffer violates the readable UTF-8 assumption.

/// A fresh port for one trap, from the first trace to the final I/O request.
pub trait SyscallPort {
    //@ ghost event: { Self → specs.Event };

    /// The write trace precedes checking the descriptor.
    fn trace_write(&mut self)
    //@ requires idle { event self.old ≡ specs.idle_event }
    //@ ensures trace { event self.new ≡ specs.trace_event }
    ;

    /// Submit the exact user range to the console. Pointer validity, UTF-8
    /// and the physical output are responsibilities of the RV64 side.
    fn write_user(&mut self, address: u64, len: u64)
    //@ requires traced { event self.old ≡ specs.trace_event }
    //@ ensures output { event self.new ≡ specs.write_event address len }
    ;

    /// Report the signed status before requesting the next application.
    fn report_exit(&mut self, code: i32)
    //@ requires idle { event self.old ≡ specs.idle_event }
    //@ ensures status { event self.new ≡ specs.exit_event code }
    ;
}
