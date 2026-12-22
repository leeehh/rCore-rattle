//! Single-hart adapters for the shared synchronization policy.

mod condvar;
mod deadlock;
mod mutex;
mod semaphore;
mod up;

pub use condvar::Condvar;
pub use deadlock::{configure, DeadlockDetector, Resource};
pub(crate) use mutex::lock;
pub use mutex::{Mutex, MutexBlocking, MutexSpin};
pub use semaphore::Semaphore;
pub use up::UPSafeCell;

use crate::hal::sync::Waiters;
use crate::platform::task::{current_task, wakeup_task, TaskControlBlock};
use alloc::{collections::VecDeque, sync::Arc};

type Queue = VecDeque<Arc<TaskControlBlock>>;

/// The resource and its FIFO are borrowed together only while in the kernel.
/// A condition-variable notification does not carry a mutex or permit.
struct Fifo<'a> {
    tasks: &'a mut Queue,
    resource: Option<&'a Resource>,
}

impl Waiters for Fifo<'_> {
    fn len(&self) -> u64 {
        self.tasks.len() as u64
    }

    fn push(&mut self) {
        self.tasks.push_back(current_task().unwrap());
    }

    fn wake(&mut self, grant: bool) {
        let task = self.tasks.pop_front().unwrap();
        if grant {
            self.resource.unwrap().acquire(&task);
        }
        wakeup_task(task);
    }
}
