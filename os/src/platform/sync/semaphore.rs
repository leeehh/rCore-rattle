use super::{Queue, UPIntrFreeCell};
use crate::kernel::sync;
use crate::platform::task::block_current_and_run_next;

struct State {
    count: u64,
    waiters: Queue,
}

pub struct Semaphore(UPIntrFreeCell<State>);

impl Semaphore {
    pub fn new(n: usize) -> Self {
        Self(unsafe {
            UPIntrFreeCell::new(State {
                count: sync::initial(n as u64),
                waiters: Queue::new(),
            })
        })
    }

    pub fn up(&self) {
        self.0
            .exclusive_session(|s| sync::up(&mut s.waiters, &mut s.count));
    }

    pub fn down(&self) {
        if !self
            .0
            .exclusive_session(|s| sync::down(&mut s.waiters, &mut s.count))
        {
            block_current_and_run_next();
        }
    }
}
