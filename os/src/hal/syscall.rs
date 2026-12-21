//@ #![dialect(Rust)]
//! Per-trap access to one task's counters, one clock or byte sample and I/O.
//! A port is released before any context switch.

//@ ghost { from native.List use set };

pub trait SyscallPort {
    //@ ghost event: { Self → specs.syscall.Event };
    //@ ghost counts: { Self → List ℕ };
    //@ ghost inputs: { Self → specs.syscall.Input };

    fn read_count(&self, id: u64) -> u64
//@ requires valid { id < 411 }
    //@ ensures element { result ≡ specs.syscall.at_id (counts self.now) id }
    ;

    fn write_count(&mut self, id: u64, value: u64)
    //@ requires valid { id < 411 }
    //@ ensures update { counts self.new ≡ set (counts self.old) id value }
    //@ ensures keep { event self.new ≡ event self.old × inputs self.new ≡ inputs self.old }
    ;

    fn trace_write(&mut self)
    //@ requires idle { event self.old ≡ specs.syscall.idle_event }
    //@ ensures trace { event self.new ≡ specs.syscall.trace_event }
    //@ ensures keep { counts self.new ≡ counts self.old × inputs self.new ≡ inputs self.old }
    ;

    fn write_user(&mut self, address: u64, len: u64)
    //@ requires traced { event self.old ≡ specs.syscall.trace_event }
    //@ ensures output { event self.new ≡ specs.syscall.write_event address len }
    //@ ensures keep { counts self.new ≡ counts self.old × inputs self.new ≡ inputs self.old }
    ;

    fn report_exit(&mut self, code: i32)
    //@ requires idle { event self.old ≡ specs.syscall.idle_event }
    //@ ensures status { event self.new ≡ specs.syscall.exit_event code }
    //@ ensures keep { counts self.new ≡ counts self.old × inputs self.new ≡ inputs self.old }
    ;

    fn report_yield(&mut self)
    //@ requires idle { event self.old ≡ specs.syscall.idle_event }
    //@ ensures suspended { event self.new ≡ specs.syscall.yield_event }
    //@ ensures keep { counts self.new ≡ counts self.old × inputs self.new ≡ inputs self.old }
    ;

    fn read_ticks(&self) -> u64
//@ ensures snapshot { result ≡ (inputs self.now).0 }
    ;

    fn write_time(&mut self, address: u64, sec: u64, usec: u64)
    //@ requires idle { event self.old ≡ specs.syscall.idle_event }
    //@ requires fraction { usec < 1000000 }
    //@ ensures words { event self.new ≡ specs.syscall.clock_event address sec usec }
    //@ ensures keep { counts self.new ≡ counts self.old × inputs self.new ≡ inputs self.old }
    ;

    fn trace_request(&mut self)
    //@ requires idle { event self.old ≡ specs.syscall.idle_event }
    //@ ensures trace { event self.new ≡ specs.syscall.query_event }
    //@ ensures keep { counts self.new ≡ counts self.old × inputs self.new ≡ inputs self.old }
    ;

    fn read_byte(&mut self, address: u64) -> u8
//@ requires logged { event self.old ≡ specs.syscall.query_event }
    //@ ensures sample { result ≡ (inputs self.old).1 }
    //@ ensures read { event self.new ≡ specs.syscall.load_event address result }
    //@ ensures keep { counts self.new ≡ counts self.old × inputs self.new ≡ inputs self.old }
    ;

    fn write_byte(&mut self, address: u64, byte: u8)
    //@ requires logged { event self.old ≡ specs.syscall.query_event }
    //@ ensures write { event self.new ≡ specs.syscall.store_event address byte }
    //@ ensures keep { counts self.new ≡ counts self.old × inputs self.new ≡ inputs self.old }
    ;
}
