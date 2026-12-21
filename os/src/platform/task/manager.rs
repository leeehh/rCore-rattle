//! Ordered run queue. The verified scheduler chooses and charges one TCB.
use super::TaskControlBlock;
use crate::hal::sched::Ready;
use crate::platform::sync::UPSafeCell;
use alloc::{collections::VecDeque, sync::Arc};
use lazy_static::*;

type Task = Arc<TaskControlBlock>;

/// An exclusive queue plus the output slot for a single dispatch.
pub struct TaskManager {
    queue: VecDeque<Task>,
    selected: Option<Task>,
}

impl Ready for TaskManager {
    fn len(&self) -> u64 {
        self.queue.len() as u64
    }
    fn stride(&self, index: u64) -> u64 {
        self.queue[index as usize].inner_exclusive_access().stride as u64
    }
    fn priority(&self, index: u64) -> u64 {
        self.queue[index as usize].inner_exclusive_access().prio as u64
    }
    fn take(&mut self, index: u64, updated: u64) {
        let task = self.queue.remove(index as usize).unwrap();
        task.inner_exclusive_access().stride = updated as usize;
        self.selected = Some(task);
    }
}

lazy_static! {
    static ref MANAGER: UPSafeCell<TaskManager> = unsafe {
        UPSafeCell::new(TaskManager {
            queue: VecDeque::new(),
            selected: None,
        })
    };
}

/// Queue a newly published child or a suspended process.
pub fn add_task(task: Task) {
    let mut mgr = MANAGER.exclusive_access();
    debug_assert!(!mgr.queue.iter().any(|other| Arc::ptr_eq(other, &task)));
    mgr.queue.push_back(task);
}

/// The idle continuation owns the selected task after this call.
pub fn fetch_task() -> Option<Task> {
    let mut mgr = MANAGER.exclusive_access();
    assert!(mgr.selected.is_none());
    if crate::kernel::task::fetch(&mut *mgr) {
        Some(mgr.selected.take().unwrap())
    } else {
        None
    }
}
