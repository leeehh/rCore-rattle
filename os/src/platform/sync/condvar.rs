use super::{Mutex, Queue, UPIntrFreeCell};
use crate::hal::sync::{Monitor, Waiters};
use crate::kernel::sync;
use crate::platform::task::{TaskContext, block_current_and_run_next, block_current_task};
use alloc::sync::Arc;

pub struct Condvar(UPIntrFreeCell<Queue>);

impl Condvar {
    pub fn new() -> Self {
        Self(unsafe { UPIntrFreeCell::new(Queue::new()) })
    }

    pub fn signal(&self) {
        self.0.exclusive_session(sync::signal);
    }

    // Device drivers still own the surrounding interrupt mask.
    pub fn wait_no_sched(&self) -> *mut TaskContext {
        self.0.exclusive_session(Waiters::push);
        block_current_task()
    }

    pub fn wait_with_mutex(&self, mutex: Arc<dyn Mutex>) {
        sync::wait(&mut Wait {
            condition: self,
            mutex,
        });
    }
}

struct Wait<'a> {
    condition: &'a Condvar,
    mutex: Arc<dyn Mutex>,
}

impl Monitor for Wait<'_> {
    fn release(&mut self) {
        self.mutex.unlock();
    }
    fn enroll(&mut self) {
        self.condition.0.exclusive_session(Waiters::push);
    }
    fn suspend(&mut self) {
        block_current_and_run_next();
    }
    fn reacquire(&mut self) {
        self.mutex.lock();
    }
}
