//! Counting semaphore. A direct handoff credits the waiter before it is ready.

use super::{Fifo, Queue, Resource, UPSafeCell};
use crate::kernel::sync;
use crate::platform::task::{block_current_and_run_next, current_task};

use alloc::sync::Arc;

/// Process-local semaphore and its detector account.
pub struct Semaphore {
    inner: UPSafeCell<Inner>,
    resource: Resource,
}

struct Inner {
    count: u64,
    tasks: Queue,
}

impl Semaphore {
    /// Initialize with the given number of permits.
    pub fn new(res_count: usize, resource: Resource) -> Self {
        Self {
            resource,
            inner: unsafe {
                UPSafeCell::new(Inner {
                    count: sync::initial(res_count as u64),
                    tasks: Queue::new(),
                })
            },
        }
    }

    /// An up may be issued by a different thread, as in a notification.
    pub fn up(&self) {
        let mut state = self.inner.exclusive_access();
        let Inner { count, tasks } = &mut *state;
        self.resource.release();
        let mut q = Fifo {
            tasks,
            resource: Some(&self.resource),
        };
        sync::up(&mut q, count);
    }

    /// Refusal precedes the count update. A sleeper resumes with a permit.
    pub fn down(self: Arc<Self>) -> bool {
        if !self.resource.request() {
            return false;
        }
        let immediate = {
            let mut state = self.inner.exclusive_access();
            let Inner { count, tasks } = &mut *state;
            let mut q = Fifo {
                tasks,
                resource: Some(&self.resource),
            };
            sync::down(&mut q, count)
        };
        if immediate {
            self.resource.acquire(&current_task().unwrap());
        } else {
            drop(self);
            block_current_and_run_next();
        }
        true
    }
}
