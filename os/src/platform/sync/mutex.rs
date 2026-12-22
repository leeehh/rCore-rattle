use super::{Queue, UPIntrFreeCell};
use crate::kernel::sync;
use crate::platform::task::{block_current_and_run_next, suspend_current_and_run_next};

pub trait Mutex: Sync + Send {
    fn lock(&self);
    fn unlock(&self);
}

pub type MutexSpin = Lock<false>;
pub type MutexBlocking = Lock<true>;

struct State {
    held: bool,
    waiters: Queue,
}

pub struct Lock<const BLOCKING: bool>(UPIntrFreeCell<State>);

impl<const BLOCKING: bool> Lock<BLOCKING> {
    pub fn new() -> Self {
        Self(unsafe {
            UPIntrFreeCell::new(State {
                held: false,
                waiters: Queue::new(),
            })
        })
    }
}

impl<const BLOCKING: bool> Mutex for Lock<BLOCKING> {
    fn lock(&self) {
        loop {
            let action = self
                .0
                .exclusive_session(|s| sync::lock(&mut s.waiters, &mut s.held, BLOCKING));
            match action {
                sync::GRANT => return,
                sync::YIELD => suspend_current_and_run_next(),
                sync::PARK => return block_current_and_run_next(),
                _ => unreachable!(),
            }
        }
    }
    fn unlock(&self) {
        self.0.exclusive_session(|s| {
            if BLOCKING {
                assert!(s.held);
            }
            if s.held {
                sync::unlock(&mut s.waiters, &mut s.held);
            }
        })
    }
}
