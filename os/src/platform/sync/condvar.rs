//! Condition variable with a FIFO of sleeping tasks.

use super::{mutex, Fifo, Queue, UPSafeCell};
use crate::hal::sync::{Monitor, Waiters};
use crate::kernel::sync;
use crate::platform::task::block_current_and_run_next;
use alloc::sync::Arc;

/// Process-local condition variable.
pub struct Condvar {
    tasks: UPSafeCell<Queue>,
}

impl Condvar {
    /// Create an empty wait queue.
    pub fn new() -> Self {
        Self {
            tasks: unsafe { UPSafeCell::new(Queue::new()) },
        }
    }

    /// Notify at most one existing waiter.
    pub fn signal(&self) {
        sync::signal(&mut Fifo {
            tasks: &mut self.tasks.exclusive_access(),
            resource: None,
        });
    }

    /// Release the associated lock, sleep, and reacquire before returning.
    pub fn wait(self: Arc<Self>, mutex_id: usize) {
        sync::wait(&mut Wait {
            cv: Some(self),
            mutex_id,
        });
    }
}

struct Wait {
    cv: Option<Arc<Condvar>>,
    mutex_id: usize,
}

impl Monitor for Wait {
    fn release(&mut self) {
        mutex::get(self.mutex_id).unlock();
    }

    fn enroll(&mut self) {
        // Transfer this thread into the queue and let go of the object
        // before suspending. The process table still owns the condition.
        let cv = self.cv.take().unwrap();
        Fifo {
            tasks: &mut cv.tasks.exclusive_access(),
            resource: None,
        }
        .push();
    }

    fn suspend(&mut self) {
        block_current_and_run_next();
    }

    fn reacquire(&mut self) {
        mutex::lock(self.mutex_id, false);
    }
}
