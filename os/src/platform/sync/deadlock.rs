//! Resource accounting shared by mutex and semaphore deadlock detection.

use super::UPSafeCell;
use crate::hal::deadlock::Scratch;
use crate::kernel::deadlock;
use crate::platform::task::{current_task, TaskControlBlock};
use alloc::{sync::Arc, vec, vec::Vec};

/// Resource allocation and pending requests.
#[derive(Default)]
pub struct DeadlockDetector {
    /// Whether to reject unsafe requests.
    pub enabled: bool,
    available: Vec<u64>,
    allocation: Vec<Vec<u64>>,
    need: Vec<(bool, u64)>,
}

/// Lazily materialized simulation. No row can mutate the real ledger. A
/// column starts at most at u64::MAX and each of at most u64::MAX rows
/// adds at most u64::MAX once, so a u128 column cannot overflow.
struct Trial<'a> {
    ledger: &'a DeadlockDetector,
    work: Vec<u128>,
    done: Vec<bool>,
}

impl Scratch for Trial<'_> {
    fn rows(&self) -> u64 {
        self.ledger.need.len() as u64
    }

    fn inspect(&self, i: u64) -> (bool, bool, bool) {
        let row = i as usize;
        let (pending, id) = self.ledger.need[row];
        let done = !self.done.is_empty() && self.done[row];
        let available = pending
            && if self.done.is_empty() {
                self.ledger.available[id as usize] > 0
            } else {
                self.work[id as usize] > 0
            };
        (done, pending, available)
    }

    fn finish(&mut self, i: u64) {
        if self.done.is_empty() {
            self.work = self
                .ledger
                .available
                .iter()
                .copied()
                .map(u128::from)
                .collect();
            self.done = vec![false; self.ledger.need.len()];
        }
        let row = i as usize;
        for (free, held) in self.work.iter_mut().zip(&self.ledger.allocation[row]) {
            *free += u128::from(*held);
        }
        self.done[row] = true;
    }
}

/// The caller holds exclusive borrows on both per-process detectors.
pub fn configure(
    mutex: &mut DeadlockDetector,
    semaphore: &mut DeadlockDetector,
    value: usize,
) -> isize {
    let (mut m, mut s) = (mutex.enabled, semaphore.enabled);
    let code = deadlock::enable(
        value as u64,
        &mut mutex.trial(),
        &mut semaphore.trial(),
        &mut m,
        &mut s,
    );
    mutex.enabled = m;
    semaphore.enabled = s;
    code as isize
}

impl DeadlockDetector {
    fn trial(&self) -> Trial<'_> {
        Trial {
            ledger: self,
            work: Vec::new(),
            done: Vec::new(),
        }
    }

    /// Check whether all threads can finish in the current snapshot.
    pub fn is_safe(&self) -> bool {
        deadlock::is_safe(&mut self.trial())
    }

    fn ensure_thread(&mut self, tid: usize) {
        self.need.resize(self.need.len().max(tid + 1), (false, 0));
        self.allocation
            .resize_with(self.need.len(), || vec![0; self.available.len()]);
    }

    /// Forget a thread without releasing its resources.
    pub fn remove_thread(&mut self, tid: usize) {
        if tid < self.need.len() {
            self.need[tid] = (false, 0);
            self.allocation[tid].fill(0);
        }
    }
}

/// A resource tracked by a detector.
pub struct Resource {
    id: usize,
    detector: Arc<UPSafeCell<DeadlockDetector>>,
}

impl Resource {
    /// Register a resource with its initial count.
    pub fn new(detector: Arc<UPSafeCell<DeadlockDetector>>, count: usize) -> Self {
        let mut state = detector.exclusive_access();
        let id = state.available.len();
        state.available.push(count as u64);
        for row in &mut state.allocation {
            row.push(0);
        }
        drop(state);
        Self { id, detector }
    }

    /// Record a pending request and return its thread ID.
    pub fn wait(&self) -> usize {
        let tid = current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid;
        let mut state = self.detector.exclusive_access();
        state.ensure_thread(tid);
        state.need[tid] = (true, self.id as u64);
        tid
    }

    /// Record a request, returning false if rejected.
    pub fn request(&self) -> bool {
        let tid = self.wait();
        let mut state = self.detector.exclusive_access();
        let next = deadlock::admit(
            &mut state.trial(),
            state.enabled,
            tid as u64,
            self.id as u64,
        );
        state.need[tid] = next;
        next.0
    }

    /// Assign one unit to a thread.
    pub fn acquire(&self, task: &TaskControlBlock) {
        let tid = task.inner_exclusive_access().res.as_ref().unwrap().tid;
        let mut state = self.detector.exclusive_access();
        state.ensure_thread(tid);
        let (free, held) =
            deadlock::grant(state.available[self.id], state.allocation[tid][self.id]);
        state.available[self.id] = free;
        state.allocation[tid][self.id] = held;
        state.need[tid] = (false, 0);
    }

    /// Return one unit from the current thread.
    pub fn release(&self) {
        let tid = current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid;
        let mut state = self.detector.exclusive_access();
        state.ensure_thread(tid);
        let (free, held) =
            deadlock::release(state.available[self.id], state.allocation[tid][self.id]);
        state.available[self.id] = free;
        state.allocation[tid][self.id] = held;
    }
}
