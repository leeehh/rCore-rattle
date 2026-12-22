//@ #![dialect(Rust)]
//! One hart. A blocked thread is not a candidate until its waiter wakes it.
use crate::hal::sched::Ready;

/// Scheduler state belongs to one TCB incarnation, never to a reusable TID.
pub struct Status {
    pub phase: u8,
}
const READY: u8 = 0;
pub const RUNNING: u8 = 1;
const BLOCKED: u8 = 2;
const EXITED: u8 = 3;

//@ #[total]
pub fn ready() -> Status
//@ ensures phase { result.phase ≡ 0 }
{
    Status { phase: READY }
}

//@ #[total]
pub fn dispatch(s: &mut Status) -> bool
//@ ensures allowed { (result ≡ true) ↔ (s.old.phase ≡ 0) }
//@ ensures active { result ≡ true → s.new.phase ≡ 1 }
//@ ensures refused { result ≡ false → s.new ≡ s.old }
{
    if s.phase != READY { return false; }
    s.phase = RUNNING;
    true
}

/// Only a voluntary yield or preemption goes straight back into the FIFO.
//@ #[total]
pub fn suspend(s: &mut Status, block: bool) -> bool
//@ requires current { s.old.phase ≡ 1 }
//@ ensures phase { s.new.phase ≡ cond block 2 0 }
//@ ensures enqueue { (result ≡ true) ↔ (s.new.phase ≡ 0) }
{
    s.phase = if block { BLOCKED } else { READY };
    !block
}

//@ #[total]
pub fn wake(s: &mut Status) -> bool
//@ ensures allowed { (result ≡ true) ↔ (s.old.phase ≡ 2) }
//@ ensures enqueue { result ≡ true → s.new.phase ≡ 0 }
//@ ensures refused { result ≡ false → s.new ≡ s.old }
{
    if s.phase != BLOCKED { return false; }
    s.phase = READY;
    true
}

//@ #[total]
pub fn retire(s: &mut Status)
//@ ensures gone { s.new.phase ≡ 3 }
{
    s.phase = EXITED;
}

pub const TEST: u64 = 0x10_0000;

//@ #[total]
pub fn shutdown(code: u32) -> u32
//@ ensures command { result ≡ cond (eqb code 0) 0x5555 0x13333 }
{
    if code == 0 { 0x5555 } else { 0x13333 }
}

//@ #[total]
pub fn fetch<Q: Ready>(queue: &mut Q) -> bool
//@ ensures empty { (result ≡ false) ↔ (Q-Ready.count queue.old ≡ 0) }
//@ ensures unchanged { result ≡ false → queue.new ≡ queue.old }
//@ ensures size { result ≡ true → Q-Ready.count queue.new + 1 ≡ Q-Ready.count queue.old }
//@ ensures head { result ≡ true → Q-Ready.selected queue.new ≡ Q-Ready.ids queue.old 0 }
//@ ensures order {
//@     result ≡ true → specs.switch.Removed 0 (Q-Ready.count queue.new)
//@          (Q-Ready.ids queue.old) (Q-Ready.ids queue.new)
//@ }
{
    if queue.len() == 0 {
        return false;
    }
    queue.take(0);
    true
}

/// Leave one unmapped guard between adjacent 8 KiB stacks. The end
/// (exclusive) must not exceed the lower Sv39 canonical half.
//@ #[total]
pub fn stack(base: u64, tid: u64) -> (bool, u64)
//@ ensures fits { (result.0 ≡ true) ↔ (base + tid * 12288 + 8192 ≤ 0x4000000000) }
//@ ensures bottom { result.0 ≡ true → result.1 ≡ base + tid * 12288 }
//@ ensures reject { result.0 ≡ false → result.1 ≡ 0 }
{
    if base > 0x40_0000_0000 || tid > 0x40_0000_0000 {
        return (false, 0);
    }
    let bottom = base + tid * 12288;
    if bottom + 8192 > 0x40_0000_0000 { (false, 0) } else { (true, bottom) }
}

/// Return a separate consume bit. A valid exit status can itself be -1 or -2.
/// Like the reference ABI, a tid must already be within the slot vector.
//@ #[total]
pub fn wait(me: u64, tid: u64, present: bool, exited: bool, code: u32) -> (bool, u32)
//@ ensures take { (result.0 ≡ true) ↔ (me ≢ tid × present ≡ true × exited ≡ true) }
//@ ensures invalid { me ≡ tid → result.1 ≡ 0xffff_ffff }
//@ ensures absent { present ≡ false → result.1 ≡ 0xffff_ffff }
//@ ensures busy { me ≢ tid → present ≡ true → exited ≡ false → result.1 ≡ 0xffff_fffe }
//@ ensures status { result.0 ≡ true → result.1 ≡ code }
{
    if me == tid || !present {
        (false, 0xffff_ffff)
    } else if !exited {
        (false, 0xffff_fffe)
    } else {
        (true, code)
    }
}
