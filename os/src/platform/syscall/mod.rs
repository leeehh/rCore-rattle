//! Implementation of syscalls
//!
//! The single entry point to all system calls, [`syscall()`], is called
//! whenever userspace wishes to perform a system call using the `ecall`
//! instruction. In this case, the processor raises an 'Environment call from
//! U-mode' exception, which is handled as one of the cases in
//! [`crate::platform::trap::trap_handler`].
//!
//! For clarity, each single syscall is implemented as its own function, named
//! `sys_` then the name of the syscall. You can find functions like this in
//! submodules, and you should also implement syscalls this way.
mod fs;
mod process;

use crate::kernel::syscall as call;
use fs::*;
use process::*;

/// handle syscall exception with `syscall_id` and other arguments
pub fn syscall(syscall_id: usize, args: [usize; 3]) -> isize {
    // 分发前计数，包含本次 sys_trace，也覆盖切换任务或不返回的调用。
    match crate::platform::task::enter_syscall(syscall_id) {
        call::WRITE => sys_write(args[0], args[1] as *const u8, args[2]),
        call::EXIT => sys_exit(args[0] as i32),
        call::YIELD => sys_yield(),
        call::GET_TIME => sys_get_time(args[0] as *mut TimeVal, args[1]),
        call::TRACE => sys_trace(args[0], args[1], args[2]),
        call::MMAP => sys_mmap(args[0], args[1], args[2]),
        call::MUNMAP => sys_munmap(args[0], args[1]),
        call::SBRK => sys_sbrk(args[0] as i32),
        _ => panic!("Unsupported syscall_id: {}", syscall_id),
    }
}
