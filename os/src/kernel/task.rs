//@ #![dialect(Rust)]
//! Round robin over one hart. Each admitted task remains runnable until it
//! exits. The current id distinguishes Running from the other live (Ready)
//! slots, so there is no second mutable copy of the Running status.

/// No task can be selected. Valid slots are always in 0..16.
pub const DONE: u64 = 16;

/// The scheduling state shared by the deployed and verified kernels.
pub struct Scheduler {
    /// Number of images loaded at boot.
    pub total: u64,
    /// The task selected for execution, or DONE after the last retirement.
    pub current: u64,
    /// Bit i records that task i has exited or has been killed.
    pub retired: u64,
}

impl Scheduler {
    /// Select slot zero. The loader rejects an empty image table.
    //@ #[total]
    pub fn new(total: u64) -> Self
//@ requires count { 0 < total × total ≤ 16 }
    //@ ensures count { result.total ≡ total }
    //@ ensures initial { specs.scheduler.SchedInitial result }
    {
        Self {
            total,
            current: 0,
            retired: 0,
        }
    }

    //@ #[total]
    fn retired_at(&self, id: u64) -> bool
//@ requires index { id < 16 }
    //@ ensures found { result ≡ specs.scheduler.Retired self.now id }
    {
        self.retired & bit(id) != 0
    }

    /// Visit distances 1..=total, including a possible self-switch at the end.
    /// The largest raw index is 2*total - 1, so one subtraction suffices.
    //@ #[total]
    fn find_next(&self) -> u64
//@ requires bounds { specs.scheduler.InRange self.now }
    //@ ensures first { specs.scheduler.First self.now result }
    {
        let mut checked: u64 = 0;
        while checked < self.total {
            let raw = self.current + checked + 1;
            let id = if raw < self.total {
                raw
            } else {
                raw - self.total
            };
            if !self.retired_at(id) {
                return id;
            }
            checked += 1;
        }
        DONE
    }

    /// Commit one rescheduling decision. Save the old id before this call
    /// and release the task manager borrow before changing kernel stacks.
    //@ #[total]
    pub fn schedule(&mut self, retire: bool) -> u64
//@ requires live { specs.scheduler.SchedLive self.old }
    //@ ensures step { specs.scheduler.SchedStep self.old retire self.new }
    //@ ensures selected { result ≡ self.new.current }
    //@ ensures running { result < 16 → specs.scheduler.SchedLive self.new }
    //@ ensures end { self.new.total ≤ result → result ≡ 16 × specs.scheduler.Exhausted self.new }
    {
        if retire {
            self.retired |= bit(self.current);
        }
        let next = self.find_next();
        self.current = next;
        next
    }
}

/// A single bit identifies one admitted task.
//@ #[total]
fn bit(i: u64) -> u64
//@ requires slot { i < 16 }
//@ ensures one_hot { result ≡ 2 ^ i }
{
    1u64 << i
}
