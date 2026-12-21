//! Trusted RV64 user-memory, counter-row and console operations.
//! This chapter has no page tables. Callers must provide a valid user range
//! and avoid aliasing live kernel or suspended task storage.
use crate::hal::syscall::SyscallPort;

pub(super) struct Syscalls<'a> {
    pub counts: &'a mut [u64; 411],
}

#[repr(C)]
struct TimeVal {
    sec: u64,
    usec: u64,
}

impl SyscallPort for Syscalls<'_> {
    fn read_count(&self, id: u64) -> u64 {
        self.counts[id as usize]
    }

    fn write_count(&mut self, id: u64, value: u64) {
        self.counts[id as usize] = value;
    }

    fn trace_write(&mut self) {
        log::trace!("kernel: sys_write");
    }

    fn write_user(&mut self, address: u64, len: u64) {
        // SAFETY: the range is readable and remains stable throughout printing.
        let bytes = unsafe { core::slice::from_raw_parts(address as *const u8, len as usize) };
        let text = core::str::from_utf8(bytes).unwrap();
        print!("{}", text);
    }

    fn report_exit(&mut self, code: i32) {
        log::trace!("[kernel] Application exited with code {}", code);
    }

    fn report_yield(&mut self) {
        log::trace!("kernel: sys_yield");
    }

    fn read_ticks(&self) -> u64 {
        log::trace!("kernel: sys_get_time");
        super::timer::now()
    }

    fn write_time(&mut self, address: u64, sec: u64, usec: u64) {
        // SAFETY: the caller supplies an aligned, writable TimeVal.
        unsafe { (address as *mut TimeVal).write(TimeVal { sec, usec }) }
    }

    fn trace_request(&mut self) {
        log::trace!("kernel: sys_trace");
    }

    fn read_byte(&mut self, address: u64) -> u8 {
        // SAFETY: the trace ABI assumes one readable byte at address.
        unsafe { (address as *const u8).read_volatile() }
    }

    fn write_byte(&mut self, address: u64, byte: u8) {
        // SAFETY: the trace ABI assumes one writable byte at address.
        unsafe { (address as *mut u8).write_volatile(byte) }
    }
}
