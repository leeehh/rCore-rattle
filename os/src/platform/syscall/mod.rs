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
mod sync;
mod thread;

use crate::kernel::syscall as call;
use fs::*;
use process::*;

/// handle syscall exception with `syscall_id` and other arguments
pub fn syscall(syscall_id: usize, args: [usize; 4]) -> isize {
    match call::operation(syscall_id as u64) {
        call::OPEN => sys_open(args[1], args[2] as u32),
        call::CLOSE => sys_close(args[0]),
        call::READ => sys_transfer(args[0], args[1], args[2], false),
        call::GETPID => crate::platform::task::current_process().getpid() as isize,
        call::FORK => sys_fork(),
        call::EXEC => sys_exec(args[0], args[1]),
        call::DUP => sys_dup(args[0]),
        call::PIPE => sys_pipe(args[0]),
        call::KILL => sys_kill(args[0], args[1] as u32),
        call::WAITPID => sys_waitpid(args[0], args[1]),
        call::WRITE => sys_transfer(args[0], args[1], args[2], true),
        call::EXIT => sys_exit(args[0] as i32),
        call::YIELD => sys_yield(),
        call::GET_TIME => sys_get_time(args[0] as *mut TimeVal, args[1]),
        call::MMAP
        | call::MUNMAP
        | call::SET_PRIORITY
        | call::SPAWN
        | call::LINK
        | call::UNLINK
        | call::FSTAT => -1,
        call::SLEEP => sync::sys_sleep(args[0]),
        call::THREAD_CREATE => thread::sys_thread_create(args[0], args[1]),
        call::GETTID => thread::sys_gettid(),
        call::WAITTID => thread::sys_waittid(args[0]) as isize,
        call::MUTEX_CREATE => sync::sys_mutex_create(args[0] == 1),
        call::MUTEX_LOCK => sync::sys_mutex_lock(args[0]),
        call::MUTEX_UNLOCK => sync::sys_mutex_unlock(args[0]),
        call::SEMAPHORE_CREATE => sync::sys_semaphore_create(args[0]),
        call::SEMAPHORE_UP => sync::sys_semaphore_up(args[0]),
        call::SEMAPHORE_DOWN => sync::sys_semaphore_down(args[0]),
        call::CONDVAR_CREATE => sync::sys_condvar_create(),
        call::CONDVAR_SIGNAL => sync::sys_condvar_signal(args[0]),
        call::CONDVAR_WAIT => sync::sys_condvar_wait(args[0], args[1]),
        call::ENABLE_DEADLOCK_DETECT => sync::sys_enable_deadlock_detect(args[0]),
        _ => panic!("Unsupported syscall_id: {}", syscall_id),
    }
}
