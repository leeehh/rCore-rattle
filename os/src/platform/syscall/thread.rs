use crate::platform::{
    mm::KERNEL_SPACE,
    task::{add_task, current_task, TaskControlBlock},
    trap::{trap_handler, TrapContext},
};
use alloc::sync::Arc;
/// thread create syscall
#[inline(never)]
pub fn sys_thread_create(entry: usize, arg: usize) -> isize {
    let task = current_task().unwrap();
    let process = task.process.upgrade().unwrap();
    // create a new thread
    let new_task = Arc::new(TaskControlBlock::new(
        Arc::clone(&process),
        task.inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .ustack_base,
        true,
    ));
    let new_task_inner = new_task.inner_exclusive_access();
    let new_task_res = new_task_inner.res.as_ref().unwrap();
    let new_task_tid = new_task_res.tid;
    let mut process_inner = process.inner_exclusive_access();
    // add new thread to current process
    let tasks = &mut process_inner.tasks;
    while tasks.len() < new_task_tid + 1 {
        tasks.push(None);
    }
    tasks[new_task_tid] = Some(Arc::clone(&new_task));
    let new_task_trap_cx = new_task_inner.get_trap_cx();
    *new_task_trap_cx = TrapContext::app_init_context(
        entry,
        new_task_res.ustack_top(),
        arg,
        KERNEL_SPACE.exclusive_access().token(),
        new_task.kstack.get_top(),
        trap_handler as *const () as usize,
    );
    drop(process_inner);
    drop(new_task_inner);
    add_task(new_task);
    new_task_tid as isize
}
/// get current thread id syscall
pub fn sys_gettid() -> isize {
    current_task()
        .unwrap()
        .inner_exclusive_access()
        .res
        .as_ref()
        .unwrap()
        .tid as isize
}

/// wait for a thread to exit syscall
///
/// thread does not exist, return -1
/// thread has not exited yet, return -2
/// otherwise, return thread's exit code
pub fn sys_waittid(tid: usize) -> i32 {
    let task = current_task().unwrap();
    let process = task.process.upgrade().unwrap();
    let me = task.inner_exclusive_access().res.as_ref().unwrap().tid;
    let mut process_inner = process.inner_exclusive_access();
    let slot = &mut process_inner.tasks[tid];
    let code = slot
        .as_ref()
        .and_then(|t| t.inner_exclusive_access().exit_code);
    let (take, result) = crate::kernel::task::wait(
        me as u64,
        tid as u64,
        slot.is_some(),
        code.is_some(),
        code.unwrap_or(0) as u32,
    );
    if take {
        *slot = None;
    }
    result as i32
}
