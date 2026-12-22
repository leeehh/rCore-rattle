//! Production queue operations with observable host-side owners and wakeups.
use crate::hal::sync::{Monitor, Waiters};
use crate::kernel::sync;
use std::collections::VecDeque;

#[derive(Default)]
struct Queue {
    caller: u64,
    queue: VecDeque<u64>,
    woken: Vec<(u64, bool)>,
}

impl Waiters for Queue {
    fn len(&self) -> u64 {
        self.queue.len() as u64
    }
    fn push(&mut self) {
        self.queue.push_back(self.caller);
    }
    fn wake(&mut self, grant: bool) {
        self.woken.push((self.queue.pop_front().unwrap(), grant));
    }
}

#[test]
fn mutex_handoff() {
    let mut q = Queue::default();
    let mut held = false;
    assert_eq!(sync::lock(&mut q, &mut held, true), sync::GRANT);
    for caller in 1..=32 {
        q.caller = caller;
        assert_eq!(sync::lock(&mut q, &mut held, true), sync::PARK);
    }
    q.caller = 33;
    for id in 1..=32 {
        sync::unlock(&mut q, &mut held);
        assert!(held);
        assert_eq!(q.woken.last(), Some(&(id, true)));
        assert_eq!(sync::lock(&mut q, &mut held, false), sync::YIELD);
        assert_eq!(q.len(), 32 - id);
    }
    sync::unlock(&mut q, &mut held);
    assert!(!held);
    assert_eq!(q.woken.len(), 32);
    assert_eq!(sync::lock(&mut q, &mut held, false), sync::GRANT);
}

#[test]
fn semaphore_balance() {
    // Enumerate every sequence of twelve down/up operations from zero,
    // one and two permits. A blocked down resumes on a subsequent up.
    for permits in 0..=2 {
        for bits in 0..4096 {
            let mut q = Queue::default();
            let mut count = sync::initial(permits);
            let mut reference = permits as i64;
            let mut tasks = VecDeque::new();
            let mut granted = Vec::new();
            for i in 0..12 {
                q.caller = i;
                if bits & (1 << i) != 0 {
                    reference -= 1;
                    assert_eq!(sync::down(&mut q, &mut count), reference >= 0);
                    if reference < 0 {
                        tasks.push_back(i);
                    }
                } else {
                    reference += 1;
                    sync::up(&mut q, &mut count);
                    if reference <= 0 {
                        granted.push((tasks.pop_front().unwrap(), true));
                    }
                }
                assert_eq!(count as i128 - sync::ZERO as i128, reference as i128);
                assert_eq!(q.queue, tasks);
                assert_eq!(q.woken, granted);
            }
        }
    }
    assert_eq!(sync::initial(sync::ZERO - 1), u64::MAX);
}

struct Ticket {
    held: bool,
    q: Queue,
}

impl Monitor for Ticket {
    fn release(&mut self) {
        sync::unlock(&mut Queue::default(), &mut self.held);
    }

    fn enroll(&mut self) {
        assert!(!self.held);
        self.q.push();
    }

    fn suspend(&mut self) {
        assert!(!self.held);
        self.q.caller = 9;
        self.q.push();
        sync::signal(&mut self.q);
        assert_eq!(self.q.woken, [(7, false)]);
        assert_eq!(self.q.queue.front(), Some(&9));
    }

    fn reacquire(&mut self) {
        let mut lock = Queue::default();
        lock.caller = 7;
        // Another thread has acquired the lock while this thread slept.
        self.held = true;
        assert_eq!(sync::lock(&mut lock, &mut self.held, true), sync::PARK);
        sync::unlock(&mut lock, &mut self.held);
        assert_eq!(lock.woken, [(7, true)]);
    }
}

#[test]
fn condition_reacquire() {
    let mut ticket = Ticket {
        held: true,
        q: Queue::default(),
    };
    ticket.q.caller = 7;
    sync::signal(&mut ticket.q);
    assert!(ticket.q.woken.is_empty());
    sync::wait(&mut ticket);
    assert!(ticket.held);
    assert_eq!(ticket.q.len(), 1);
    sync::signal(&mut ticket.q);
    assert_eq!(ticket.q.woken, [(7, false), (9, false)]);
}
