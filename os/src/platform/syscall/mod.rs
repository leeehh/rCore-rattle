use crate::kernel::syscall as abi;

mod fs;
mod gui;
mod input;
mod net;
mod process;
mod sync;
mod thread;

use fs::*;
use gui::*;
use input::*;
use net::*;
use process::*;
use sync::*;
use thread::*;

pub fn syscall(syscall_id: usize, args: [usize; 3]) -> isize {
    match abi::operation(syscall_id as u64) {
        abi::DUP => sys_dup(args[0]),
        abi::CONNECT => sys_connect(args[0] as _, args[1] as _, args[2] as _),
        abi::LISTEN => sys_listen(args[0] as _),
        abi::ACCEPT => sys_accept(args[0] as _),
        abi::OPEN => sys_open(args[0] as *const u8, args[1] as u32),
        abi::CLOSE => sys_close(args[0]),
        abi::PIPE => sys_pipe(args[0] as *mut usize),
        abi::READ => sys_read(args[0], args[1] as *const u8, args[2]),
        abi::WRITE => sys_write(args[0], args[1] as *const u8, args[2]),
        abi::EXIT => sys_exit(args[0] as i32),
        abi::SLEEP => sys_sleep(args[0]),
        abi::YIELD => sys_yield(),
        abi::KILL => sys_kill(args[0], args[1] as u32),
        abi::GET_TIME => sys_get_time(),
        abi::GETPID => sys_getpid(),
        abi::FORK => sys_fork(),
        abi::EXEC => sys_exec(args[0] as *const u8, args[1] as *const usize),
        abi::WAITPID => sys_waitpid(args[0] as isize, args[1] as *mut i32),
        abi::THREAD_CREATE => sys_thread_create(args[0], args[1]),
        abi::GETTID => sys_gettid(),
        abi::WAITTID => sys_waittid(args[0]) as isize,
        abi::MUTEX_CREATE => sys_mutex_create(args[0] == 1),
        abi::MUTEX_LOCK => sys_mutex_lock(args[0]),
        abi::MUTEX_UNLOCK => sys_mutex_unlock(args[0]),
        abi::SEMAPHORE_CREATE => sys_semaphore_create(args[0]),
        abi::SEMAPHORE_UP => sys_semaphore_up(args[0]),
        abi::SEMAPHORE_DOWN => sys_semaphore_down(args[0]),
        abi::CONDVAR_CREATE => sys_condvar_create(),
        abi::CONDVAR_SIGNAL => sys_condvar_signal(args[0]),
        abi::CONDVAR_WAIT => sys_condvar_wait(args[0], args[1]),
        abi::FRAMEBUFFER => sys_framebuffer(),
        abi::FRAMEBUFFER_FLUSH => sys_framebuffer_flush(),
        abi::EVENT_GET => sys_event_get(),
        abi::KEY_PRESSED => sys_key_pressed(),
        _ => panic!("Unsupported syscall_id: {}", syscall_id),
    }
}
