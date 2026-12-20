//! Trusted chapter 2 user memory and console access.

use crate::hal::syscall::SyscallPort;

pub(super) struct Syscalls;

impl SyscallPort for Syscalls {
    fn trace_write(&mut self) {
        log::trace!("kernel: sys_write");
    }

    fn write_user(&mut self, address: u64, len: u64) {
        // SAFETY: this chapter assumes a valid readable buffer for the
        // duration of the syscall. There is no user address space yet.
        let bytes = unsafe { core::slice::from_raw_parts(address as *const u8, len as usize) };
        let text = core::str::from_utf8(bytes).unwrap();
        print!("{}", text);
    }

    fn report_exit(&mut self, code: i32) {
        log::trace!("[kernel] Application exited with code {}", code);
    }
}
