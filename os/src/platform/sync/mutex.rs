//! Spin-style and sleeping locks share a single admission and handoff policy.

use super::{Fifo, Queue, Resource, UPSafeCell};
use crate::kernel::sync;
use crate::platform::task::{
    block_current_and_run_next, current_process, current_task, suspend_current_and_run_next,
};

use alloc::sync::Arc;

/// Mutex operations accessible to a process and its condition variables.
pub trait Mutex: Sync + Send {
    /// Resource accounting for this mutex.
    fn resource(&self) -> &Resource;
    /// Make one attempt without switching stacks.
    fn attempt(&self) -> u8;
    /// Unlock the mutex.
    fn unlock(&self);
}

/// The spin-style variant never enqueues a waiter.
pub type MutexSpin = MutexImpl<false>;
/// The blocking variant transfers ownership to the oldest waiter.
pub type MutexBlocking = MutexImpl<true>;

/// One lock and its account in the process's mutex detector.
pub struct MutexImpl<const BLOCKING: bool> {
    inner: UPSafeCell<Inner>,
    resource: Resource,
}

struct Inner {
    held: bool,
    tasks: Queue,
}

impl<const BLOCKING: bool> MutexImpl<BLOCKING> {
    /// Construct an unlocked mutex.
    pub fn new(resource: Resource) -> Self {
        Self {
            inner: unsafe {
                UPSafeCell::new(Inner {
                    held: false,
                    tasks: Queue::new(),
                })
            },
            resource,
        }
    }
}

impl<const BLOCKING: bool> Mutex for MutexImpl<BLOCKING> {
    fn resource(&self) -> &Resource {
        &self.resource
    }

    fn attempt(&self) -> u8 {
        let mut state = self.inner.exclusive_access();
        let Inner { held, tasks } = &mut *state;
        let mut q = Fifo {
            tasks,
            resource: Some(&self.resource),
        };
        let action = sync::lock(&mut q, held, BLOCKING);
        if action == sync::GRANT {
            self.resource.acquire(&current_task().unwrap());
        }
        action
    }

    fn unlock(&self) {
        let mut state = self.inner.exclusive_access();
        let Inner { held, tasks } = &mut *state;
        if BLOCKING {
            assert!(*held);
        }
        self.resource.release();
        let mut q = Fifo {
            tasks,
            resource: Some(&self.resource),
        };
        sync::unlock(&mut q, held);
    }
}

// Process-local mutex slots cannot be destroyed or rebound during a call.
pub(super) fn get(id: usize) -> Arc<dyn Mutex> {
    let process = current_process();
    let inner = process.inner_exclusive_access();
    Arc::clone(inner.mutex_list[id].as_ref().unwrap())
}

/// An explicit lock request checks admission. A condition waiter records
/// its need directly when reentering the same critical section.
pub(crate) fn lock(id: usize, checked: bool) -> bool {
    if checked {
        if !get(id).resource().request() {
            return false;
        }
    } else {
        get(id).resource().wait();
    }
    loop {
        // Keep no Arc on a stack that the main thread may abandon.
        let action = get(id).attempt();
        match action {
            sync::YIELD => suspend_current_and_run_next(),
            sync::PARK => {
                block_current_and_run_next();
                return true;
            }
            sync::GRANT => return true,
            _ => unreachable!(),
        }
    }
}
