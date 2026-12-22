//! One hart, an idle continuation and a queue of runnable processes.
//! The scheduler borrows these structures only between assembly switches.
mod context;
mod id;
mod manager;
mod processor;
mod switch;
#[allow(clippy::module_inception)]
mod task;

use crate::kernel::process;
use crate::platform::fs::image;
use alloc::sync::Arc;
use lazy_static::*;
pub use manager::{fetch_task, TaskManager};
use switch::__switch;
pub(crate) use task::TaskControlBlockInner;
pub use task::{TaskControlBlock, TaskStatus};

pub use context::TaskContext;
pub use id::{kstack_alloc, pid_alloc, KernelStack, PidHandle};
use manager::add_task;
pub(crate) use manager::lookup;
pub use processor::{
    current_task, current_trap_cx, current_user_token, run_tasks, schedule, take_current_task,
    Processor,
};
/// Suspend the current 'Running' task and run the next task in task list.
pub fn suspend_current_and_run_next() {
    // There must be an application running.
    let task = take_current_task().unwrap();

    // ---- access current TCB exclusively
    let mut task_inner = task.inner_exclusive_access();
    task_inner.task_status = TaskStatus::Ready;
    let task_cx_ptr = &raw mut task_inner.task_cx;
    drop(task_inner);
    // ---- release current PCB

    // push back to ready queue.
    add_task(task);
    // jump to scheduling cycle
    schedule(task_cx_ptr);
}

/// The parent still owns the TCB. The running reference must be
/// discarded before switching away from this stack for the last time.
struct Exiting<'a>(&'a mut TaskControlBlockInner);

impl crate::hal::process::Departure for Exiting<'_> {
    fn zombie(&mut self, code: u32) {
        self.0.task_status = TaskStatus::Zombie;
        self.0.exit_code = code as i32;
    }
    fn adopt(&mut self, index: u64) {
        let child = &self.0.children[index as usize];
        child.inner_exclusive_access().parent = Some(Arc::downgrade(&INITPROC));
        INITPROC
            .inner_exclusive_access()
            .children
            .push(child.clone());
    }
    fn detach(&mut self) {
        self.0.children.clear();
    }
    fn recycle(&mut self) {
        self.0.memory_set.recycle_data_pages();
        crate::kernel::fs::fd::release(&mut self.0.files);
    }
}

/// Exit, retire the root and save the obsolete continuation only to scratch.
pub fn exit_current_and_run_next(code: i32) -> ! {
    let task = take_current_task().unwrap();
    manager::retire(&task);
    {
        let mut inner = task.inner_exclusive_access();
        let count = inner.children.len() as u64;
        if !process::exit(
            &mut Exiting(&mut inner),
            task.pid.0 as u64,
            count,
            code as u32,
        ) {
            println!("[kernel] Idle process exit with exit_code {} ...", code);
            panic!("All applications completed!");
        }
    }
    drop(task);
    let mut scratch = TaskContext::zero_init();
    schedule(&mut scratch);
    unreachable!("resumed an exited process")
}

/// Publish only after the final Trap frame has been initialized.
pub(crate) fn publish(parent: &Arc<TaskControlBlock>, child: Arc<TaskControlBlock>) -> isize {
    struct Pending<'a> {
        parent: &'a Arc<TaskControlBlock>,
        child: Arc<TaskControlBlock>,
    }
    impl crate::hal::process::Publication for Pending<'_> {
        fn link(&mut self) {
            self.child.inner_exclusive_access().parent = Some(Arc::downgrade(self.parent));
            self.parent
                .inner_exclusive_access()
                .children
                .push(self.child.clone());
        }
        fn enqueue(&mut self) {
            manager::publish(self.child.clone());
        }
    }
    let pid = child.getpid();
    process::publish(&mut Pending { parent, child });
    pid as isize
}

pub(crate) fn checked_return_token(kernel: u64, handler: u64, bridge: u64) -> usize {
    use crate::kernel::trap;
    let task = current_task().unwrap();
    let inner = task.inner_exclusive_access();
    assert!(inner.task_status == TaskStatus::Running);
    let user = inner.get_user_token();
    let view = crate::platform::mm::PageTable::from_token(user);
    assert!(trap::return_mappings(
        &view,
        user as u64,
        kernel,
        inner.trap_cx_ppn.0 as u64,
        bridge
    ));
    assert!(trap::metadata(
        inner.get_trap_cx(),
        task.kernel_stack.0 as u64,
        kernel,
        handler
    ));
    user
}

lazy_static! {
    /// Creation of initial process
    ///
    /// the name "initproc" may be changed to any other app name like "usertests",
    /// but we have user_shell, so we don't need to change it.
    pub static ref INITPROC: Arc<TaskControlBlock> = Arc::new(TaskControlBlock::new(
        &image("ch7b_initproc").expect("missing ch7b_initproc")
    ));
}

///Add init process to the manager
pub fn add_initproc() {
    manager::publish(INITPROC.clone());
}
