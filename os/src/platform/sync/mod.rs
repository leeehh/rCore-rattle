mod condvar;
mod mutex;
mod semaphore;
mod up;

pub use condvar::Condvar;
pub use mutex::{Mutex, MutexBlocking, MutexSpin};
pub use semaphore::Semaphore;
pub use up::{UPIntrFreeCell, UPIntrRefMut};

use crate::platform::task::{TaskControlBlock, current_task, wakeup_task};
use alloc::{collections::VecDeque, sync::Arc};

type Queue = VecDeque<Arc<TaskControlBlock>>;

// Lock/semaphore credit is passed by directly waking the front waiter.
// The resumed thread continues after block_current_and_run_next.
impl crate::hal::sync::Waiters for Queue {
    fn len(&self) -> u64 { self.len() as u64 }
    fn push(&mut self) { self.push_back(current_task().unwrap()); }
    fn wake(&mut self, _grant: bool) { wakeup_task(self.pop_front().unwrap()); }
}
