//! Implementation of process [`ProcessControlBlock`] and task(thread) [`TaskControlBlock`] management mechanism
//!
//! Here is the entry for task scheduling required by other modules
//! (such as syscall or clock interrupt).
//! By suspending or exiting the current task, you can
//! modify the task state, manage the task queue through TASK_MANAGER (in task/manager.rs) ,
//! and switch the control flow through PROCESSOR (in task/processor.rs) .
//!
//! Be careful when you see [`__switch`]. Control flow around this function
//! might not be what you expect.

mod context;
mod id;
mod manager;
mod process;
mod processor;
mod signal;
mod switch;
#[allow(clippy::module_inception)]
mod task;

use self::id::TaskUserRes;
use crate::platform::fs::image;
use crate::platform::task::manager::add_stopping_task;
use crate::platform::timer::remove_timer;
use alloc::{sync::Arc, vec::Vec};
use lazy_static::*;
use manager::fetch_task;
pub(super) use process::{ProcessControlBlock, ProcessControlBlockInner};
use switch::__switch;

use crate::kernel::task as sched;
pub use context::TaskContext;
pub use id::{kstack_alloc, pid_alloc, KernelStack, PidHandle};
pub use manager::{add_task, pid2process, remove_from_pid2process, remove_task, wakeup_task};
pub use processor::{
    current_kstack_top, current_process, current_task, current_trap_cx, current_trap_cx_user_va,
    current_user_token, run_tasks, schedule, take_current_task,
};
pub use signal::SignalFlags;
pub use task::TaskControlBlock;

/// Return the active thread to the tail of the ready queue.
pub fn suspend_current_and_run_next() {
    suspend(false);
}

/// Resume this kernel call only after a wake and a new dispatch.
pub fn block_current_and_run_next() {
    suspend(true);
}

fn suspend(block: bool) {
    let task = take_current_task().unwrap();
    let mut inner = task.inner_exclusive_access();
    let saved = &mut inner.task_cx as *mut TaskContext;
    assert_eq!(inner.status.phase, sched::RUNNING);
    let enqueue = sched::suspend(&mut inner.status, block);
    drop(inner);
    if enqueue {
        add_task(task);
    } else {
        // The PCB and wait object retain this TCB. A cancelled continuation
        // must not keep a strong reference to its own stack.
        drop(task);
    }
    schedule(saved);
}

struct Exiting<'a>(&'a ProcessControlBlock);

impl crate::hal::process::Departure for Exiting<'_> {
    fn zombie(&mut self, code: u32) {
        remove_from_pid2process(self.0.getpid());
        let mut p = self.0.inner_exclusive_access();
        p.is_zombie = true;
        p.exit_code = code as i32;
    }
    fn adopt(&mut self, i: u64) {
        let child = self.0.inner_exclusive_access().children[i as usize].clone();
        child.inner_exclusive_access().parent = Some(Arc::downgrade(&INITPROC));
        INITPROC.inner_exclusive_access().children.push(child);
    }
    fn detach(&mut self) {
        self.0.inner_exclusive_access().children.clear();
    }
    fn recycle(&mut self) {
        // Drop thread mappings before recycling the image. Each destructor
        // needs the PCB, so run them outside the exclusive borrow.
        let mut retired = Vec::<TaskUserRes>::new();
        let p = self.0.inner_exclusive_access();
        for task in p.tasks.iter().flatten() {
            remove_inactive_task(task.clone());
            let mut thread = task.inner_exclusive_access();
            sched::retire(&mut thread.status);
            // A discarded kernel stack will never run its local destructors.
            thread.pipe_call = None;
            if let Some(res) = thread.res.take() {
                retired.push(res);
            }
        }
        drop(p);
        drop(retired);
        let mut p = self.0.inner_exclusive_access();
        p.memory_set.recycle_data_pages();
        crate::kernel::fs::fd::release(&mut p.files);
        p.tasks.clear();
    }
}

/// Exit the current 'Running' task and run the next task in task list.
pub fn exit_current_and_run_next(exit_code: i32) -> ! {
    trace!(
        "kernel: pid[{}] exit_current_and_run_next",
        current_task().unwrap().process.upgrade().unwrap().getpid()
    );
    // take from Processor
    let task = take_current_task().unwrap();
    let mut task_inner = task.inner_exclusive_access();
    let process = task.process.upgrade().unwrap();
    let tid = task_inner.res.as_ref().unwrap().tid;
    assert_eq!(task_inner.status.phase, sched::RUNNING);
    sched::retire(&mut task_inner.status);
    task_inner.exit_code = Some(exit_code);
    task_inner.res = None;
    // here we do not remove the thread since we are still using the kstack
    // it will be deallocated when sys_waittid is called
    drop(task_inner);

    // Move the task to stop-wait status, to avoid kernel stack from being freed
    if tid == 0 {
        add_stopping_task(task);
    } else {
        drop(task);
    }
    // however, if this is the main thread of current process
    // the process should terminate at once
    if tid == 0 {
        let pid = process.getpid();
        let count = process.inner_exclusive_access().children.len();
        if !crate::kernel::process::exit(
            &mut Exiting(&process),
            pid as u64,
            count as u64,
            exit_code as u32,
        ) {
            let cmd = crate::kernel::task::shutdown(exit_code as u32);
            // Supervisor-only VIRT_TEST identity mapping, installed at boot.
            unsafe {
                (crate::kernel::task::TEST as *mut u32).write_volatile(cmd);
            }
            loop {
                unsafe { core::arch::asm!("wfi") }
            }
        }
    }
    drop(process);
    // we do not have to save task context
    let mut _unused = TaskContext::zero_init();
    schedule(&mut _unused as *mut _);
    unreachable!("exited thread resumed")
}

lazy_static! {
    /// Creation of initial process
    ///
    /// the name "initproc" may be changed to any other app name like "usertests",
    /// but we have user_shell, so we don't need to change it.
    pub static ref INITPROC: Arc<ProcessControlBlock> = {
        ProcessControlBlock::new(&image("ch8b_initproc").expect("missing ch8b_initproc"))
    };
}

///Add init process to the manager
pub fn add_initproc() {
    let _initproc = INITPROC.clone();
}

/// Check if the current task has any signal to handle
pub fn check_signals_of_current() -> Option<(i32, &'static str)> {
    let process = current_process();
    let process_inner = process.inner_exclusive_access();
    process_inner.signals.check_error()
}

/// Add signal to the current task
pub fn current_add_signal(signal: SignalFlags) {
    let process = current_process();
    let mut process_inner = process.inner_exclusive_access();
    process_inner.signals |= signal;
}

/// the inactive(blocked) tasks are removed when the PCB is deallocated.(called by exit_current_and_run_next)
pub fn remove_inactive_task(task: Arc<TaskControlBlock>) {
    remove_task(Arc::clone(&task));
    trace!("kernel: remove_inactive_task .. remove_timer");
    remove_timer(task);
}

pub(crate) fn checked_return_token(kernel: u64, handler: u64, bridge: u64) -> usize {
    use crate::kernel::trap;
    let task = current_task().unwrap();
    let inner = task.inner_exclusive_access();
    assert_eq!(inner.status.phase, sched::RUNNING);
    let user = task.get_user_token();
    let view = crate::platform::mm::PageTable::from_token(user);
    assert!(trap::return_mappings(
        &view,
        user as u64,
        kernel,
        inner.trap_cx_ppn.0 as u64,
        bridge,
        inner.res.as_ref().unwrap().tid as u64
    ));
    assert!(trap::metadata(
        inner.get_trap_cx(),
        task.kstack.0 as u64,
        kernel,
        handler
    ));
    user
}
