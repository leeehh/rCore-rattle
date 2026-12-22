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
mod signal;

use crate::kernel::syscall as call;
use fs::*;
use process::*;

/// handle syscall exception with `syscall_id` and other arguments
pub fn syscall(syscall_id: usize, args: [usize; 4]) -> isize {
    trace!(
        "kernel:pid[{}] syscall {}",
        crate::platform::task::current_task().unwrap().getpid(),
        syscall_id
    );
    match call::operation(syscall_id as u64) {
        call::OPEN => sys_open(args[1], args[2] as u32),
        call::CLOSE => sys_close(args[0]),
        call::LINK => sys_link(args[1], args[3]),
        call::UNLINK => sys_unlink(args[1]),
        call::FSTAT => sys_fstat(args[0], args[1]),
        call::READ => sys_transfer(args[0], args[1], args[2], false),
        call::GETPID => crate::platform::task::current_task().unwrap().getpid() as isize,
        call::SET_PRIORITY => sys_set_priority(args[0]),
        call::FORK => sys_fork(),
        call::EXEC => sys_exec(args[0], args[1]),
        call::DUP => sys_dup(args[0]),
        call::PIPE => sys_pipe(args[0]),
        call::KILL => signal::sys_kill(args[0], args[1] as u64),
        call::SIGACTION => signal::sys_sigaction(args[0] as u64, args[1], args[2]),
        call::SIGPROCMASK => signal::sys_sigprocmask(args[0] as u32),
        call::SIGRETURN => signal::sys_sigreturn(),
        call::SPAWN => sys_spawn(args[0]),
        call::WAITPID => sys_waitpid(args[0], args[1]),
        call::WRITE => sys_transfer(args[0], args[1], args[2], true),
        call::EXIT => sys_exit(args[0] as i32),
        call::YIELD => sys_yield(),
        call::GET_TIME => sys_get_time(args[0] as *mut TimeVal, args[1]),
        call::MMAP => sys_mmap(args[0], args[1], args[2]),
        call::MUNMAP => sys_munmap(args[0], args[1]),
        call::SBRK => sys_sbrk(args[0] as i32),
        _ => panic!("Unsupported syscall_id: {}", syscall_id),
    }
}
