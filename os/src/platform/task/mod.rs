//! Task management implementation
//!
//! Everything about task management, like starting and switching tasks is
//! implemented here.
//!
//! A single global instance of [`TaskManager`] called `TASK_MANAGER` controls
//! all the tasks in the operating system.
//!
//! Be careful when you see `__switch` ASM function in `switch.S`. Control flow around this function
//! might not be what you expect.

mod context;
mod switch;
#[allow(clippy::module_inception)]
mod task;

use crate::kernel::syscall;
use crate::kernel::task::{Scheduler, DONE};
use crate::platform::loader::get_num_app;
use crate::platform::mm::{MapPermission, VirtAddr};
use crate::platform::sync::UPSafeCell;
use crate::platform::trap::TrapContext;
use alloc::vec::Vec;
use lazy_static::*;
use switch::__switch;
pub use task::TaskControlBlock;

pub use context::TaskContext;

/// The task manager, where all the tasks are managed.
///
/// Functions implemented on `TaskManager` deals with all task state transitions
/// and task context switching. For convenience, you can find wrappers around it
/// in the module level.
///
/// Most of `TaskManager` are hidden behind the field `inner`, to defer
/// borrowing checks to runtime. You can see examples on how to use `inner` in
/// existing functions on `TaskManager`.
pub struct TaskManager {
    /// use inner value to get mutable access
    inner: UPSafeCell<TaskManagerInner>,
}

/// The task manager inner in 'UPSafeCell'
struct TaskManagerInner {
    /// task list
    tasks: Vec<TaskControlBlock>,
    /// Owns the only running id and retirement bitmap.
    scheduler: Scheduler,
}

lazy_static! {
    /// a `TaskManager` global instance through lazy_static!
    pub static ref TASK_MANAGER: TaskManager = {
        println!("init TASK_MANAGER");
        let num_app = get_num_app();
        println!("num_app = {}", num_app);
        assert!((1..=64).contains(&num_app));
        let tasks = crate::platform::prepare_tasks(num_app);
        TaskManager {
            inner: unsafe {
                UPSafeCell::new(TaskManagerInner {
                    tasks,
                    scheduler: Scheduler::new(num_app as u64),
                })
            },
        }
    };
}

impl TaskManager {
    /// All initial kernel stack mappings have been synchronized by prepare_tasks.
    fn run_first_task(&self) -> ! {
        let inner = self.inner.exclusive_access();
        let first = inner.scheduler.current as usize;
        let next = &inner.tasks[first].task_cx as *const TaskContext;
        drop(inner);
        let mut boot = core::mem::MaybeUninit::<TaskContext>::uninit();
        // SAFETY: switch.S writes all 14 words. This stack cannot be scheduled.
        unsafe { __switch(boot.as_mut_ptr(), next) };
        panic!("unreachable in run_first_task!");
    }

    /// Commit the decision while holding the sole borrow. The continuation
    /// being saved belongs to the source, even after current has changed.
    fn schedule(&self, retire: bool) {
        let mut inner = self.inner.exclusive_access();
        let prev = inner.scheduler.current as usize;
        let next = inner.scheduler.schedule(retire);
        if next == DONE {
            drop(inner);
            panic!("All applications completed!");
        }
        let tasks = inner.tasks.as_mut_ptr();
        drop(inner);
        // SAFETY: the vector is never resized after boot. Both ids are in
        // bounds and switch.S saves all registers before any loads, including
        // when the two pointers alias. No RefMut survives the handoff.
        unsafe {
            __switch(
                &raw mut (*tasks.add(prev)).task_cx,
                &raw const (*tasks.add(next as usize)).task_cx,
            );
        }
    }

    /// Get the current 'Running' task's token.
    fn get_current_token(&self) -> usize {
        let inner = self.inner.exclusive_access();
        inner.tasks[inner.scheduler.current as usize].get_user_token()
    }

    /// Get the current 'Running' task's trap contexts.
    fn get_current_trap_cx(&self) -> &'static mut TrapContext {
        let inner = self.inner.exclusive_access();
        inner.tasks[inner.scheduler.current as usize].get_trap_cx()
    }

    /// 定位当前任务并申请匿名映射，返回时释放任务管理器的借用。
    fn mmap_current(
        &self,
        start: VirtAddr,
        end: VirtAddr,
        permission: MapPermission,
    ) -> Option<()> {
        let mut inner = self.inner.exclusive_access();
        let current = inner.scheduler.current as usize;
        inner.tasks[current].mmap(start, end, permission)
    }

    /// 定位当前任务并取消映射，借用仅在本次操作期间持有。
    fn munmap_current(&self, start: VirtAddr, end: VirtAddr) -> Option<()> {
        let mut inner = self.inner.exclusive_access();
        let current = inner.scheduler.current as usize;
        inner.tasks[current].munmap(start, end)
    }

    /// Change the current 'Running' task's program break
    pub fn change_current_program_brk(&self, size: i32) -> Option<usize> {
        let mut inner = self.inner.exclusive_access();
        let cur = inner.scheduler.current as usize;
        inner.tasks[cur].change_program_brk(size)
    }
}

/// Record the ecall and release the task manager before executing it.
pub fn enter_syscall(id: usize) -> u8 {
    let mut inner = TASK_MANAGER.inner.exclusive_access();
    let i = inner.scheduler.current as usize;
    syscall::enter(&mut inner.tasks[i].syscall_counts, id as u64)
}

/// Read the running task's counter row.
pub fn current_syscall_count(id: usize) -> usize {
    let inner = TASK_MANAGER.inner.exclusive_access();
    let i = inner.scheduler.current as usize;
    syscall::query(&inner.tasks[i].syscall_counts, id as u64) as usize
}

/// Run the first task in task list.
pub fn run_first_task() -> ! {
    TASK_MANAGER.run_first_task();
}

/// Suspend the current task, including a possible switch back to itself.
pub fn suspend_current_and_run_next() {
    TASK_MANAGER.schedule(false);
}

/// Exit or kill the current application. Retired slots are never selected.
pub fn exit_current_and_run_next() -> ! {
    TASK_MANAGER.schedule(true);
    unreachable!("a retired application was resumed")
}

/// Get the current 'Running' task's token.
pub fn current_user_token() -> usize {
    TASK_MANAGER.get_current_token()
}

/// Match the selected TCB to the hardware-visible return path. The user
/// and kernel leaf checks use the same physical memory via the direct map.
pub(crate) fn checked_return_token(kernel: u64, handler: u64, bridge: u64) -> usize {
    use crate::kernel::trap;
    let inner = TASK_MANAGER.inner.exclusive_access();
    let id = inner.scheduler.current;
    let task = &inner.tasks[id as usize];
    let user = task.get_user_token();
    let view = crate::platform::mm::PageTable::from_token(user);
    assert!(trap::return_mappings(
        &view,
        user as u64,
        kernel,
        task.trap_cx_ppn.0 as u64,
        bridge,
    ));
    assert!(trap::metadata(task.get_trap_cx(), id, kernel, handler));
    user
}

/// Get the current 'Running' task's trap contexts.
pub fn current_trap_cx() -> &'static mut TrapContext {
    TASK_MANAGER.get_current_trap_cx()
}

/// 向系统调用层提供当前任务的匿名映射接口。
pub fn mmap_current_task(start: VirtAddr, end: VirtAddr, permission: MapPermission) -> Option<()> {
    TASK_MANAGER.mmap_current(start, end, permission)
}

/// 向系统调用层提供当前任务的取消映射接口。
pub fn munmap_current_task(start: VirtAddr, end: VirtAddr) -> Option<()> {
    TASK_MANAGER.munmap_current(start, end)
}

/// Change the current 'Running' task's program break
pub fn change_program_brk(size: i32) -> Option<usize> {
    TASK_MANAGER.change_current_program_brk(size)
}
