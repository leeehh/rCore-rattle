//@ #![dialect(Rust)]
//! Stable minimum-stride scheduling over a dynamically sized ready queue.
use crate::hal::sched::Ready;

/// Return the earliest minimum, or the length for an empty queue.
//@ #[total]
pub fn select<Q: Ready>(queue: &Q) -> u64
//@ ensures rank { result ≤ Q-Ready.count queue.now }
//@ ensures empty { (result ≡ Q-Ready.count queue.now) ↔ (Q-Ready.count queue.now ≡ 0) }
//@ ensures first { 0 < Q-Ready.count queue.now → specs.switch.First (Q-Ready.scores queue.now) (Q-Ready.count queue.now) result }
{
    let size = queue.len();
    if size == 0 {
        return 0;
    }
    let mut best = 0u64;
    let mut index = 1u64;
    while index < size {
        if queue.stride(index) < queue.stride(best) {
            best = index;
        }
        index += 1;
    }
    best
}

/// Interpret the original XLEN argument as a signed priority.
//@ #[total]
pub fn valid_priority(bits: u64) -> bool
//@ ensures accepted { (result ≡ true) ↔ (2 ≤ bits × bits < 2 ^ 63) }
{
    bits >= 2 && bits < 0x8000_0000_0000_0000
}

/// Charge only the removed entry. Very large priorities have zero step.
//@ #[total]
pub fn charge(stride: u64, prio: u64) -> u64
//@ requires valid { 2 ≤ prio × prio < 2 ^ 63 }
//@ requires room { stride + 65536 / prio < 2 ^ 64 }
//@ ensures step { result ≡ stride + 65536 / prio }
{
    stride + 65536 / prio
}

/// Commit one scheduling decision. An empty queue leaves idle in control.
/// The no-overflow assumption concerns one charge, not a fairness bound.
//@ #[total]
pub fn fetch<Q: Ready>(queue: &mut Q) -> bool
//@ requires valid {
//@     (i : ℕ) → i < Q-Ready.count queue.old →
//@     2 ≤ Q-Ready.priorities queue.old i × Q-Ready.priorities queue.old i < 2 ^ 63
//@     × Q-Ready.scores queue.old i + 65536 / Q-Ready.priorities queue.old i < 2 ^ 64
//@ }
//@ ensures empty { (result ≡ false) ↔ (Q-Ready.count queue.old ≡ 0) }
//@ ensures unchanged { result ≡ false → queue.new ≡ queue.old }
//@ ensures size { result ≡ true → Q-Ready.count queue.new + 1 ≡ Q-Ready.count queue.old }
//@ ensures chosen {
//@     result ≡ true → specs.switch.First (Q-Ready.scores queue.old) (Q-Ready.count queue.old)
//@          (Q-Ready.removed queue.new)
//@ }
//@ ensures charged {
//@     result ≡ true → Q-Ready.charged queue.new ≡ Q-Ready.scores queue.old (Q-Ready.removed queue.new)
//@          + 65536 / Q-Ready.priorities queue.old (Q-Ready.removed queue.new)
//@ }
//@ ensures selected { result ≡ true → Q-Ready.selected queue.new ≡ Q-Ready.ids queue.old (Q-Ready.removed queue.new) }
//@ ensures order {
//@     result ≡ true → specs.switch.Removed (Q-Ready.removed queue.new) (Q-Ready.count queue.new)
//@          (Q-Ready.ids queue.old) (Q-Ready.ids queue.new)
//@ }
//@ ensures rest {
//@     result ≡ true → specs.switch.Removed (Q-Ready.removed queue.new) (Q-Ready.count queue.new)
//@          (Q-Ready.scores queue.old) (Q-Ready.scores queue.new)
//@       × specs.switch.Removed (Q-Ready.removed queue.new) (Q-Ready.count queue.new)
//@          (Q-Ready.priorities queue.old) (Q-Ready.priorities queue.new)
//@ }
{
    let index = select(queue);
    if index == queue.len() {
        return false;
    }
    let updated = charge(queue.stride(index), queue.priority(index));
    queue.take(index, updated);
    true
}
