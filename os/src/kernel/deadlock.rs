//@ #![dialect(Rust)]
//! Single-unit deadlock detection on a private copy of the available vector.

use crate::hal::deadlock::Scratch;

/// Return the first eligible row, or the row count and a stalled witness.
/// An exhausted scan with no unfinished row returns two sentinels.
//@ #[total]
fn pick<P: Scratch>(board: &P) -> (u64, u64)
//@ ensures bounded { (P-Scratch.snap board.now).rows < 2 ^ 64 }
//@ ensures selected { specs.deadlock.Pick (P-Scratch.snap board.now) result.0 result.1 }
{
    let count = board.rows();
    let mut stalled = count;
    let mut index = 0u64;
    while index < count {
        let row = board.inspect(index);
        if !row.0 {
            if !row.1 || row.2 {
                return (index, count);
            }
            stalled = index;
        }
        index += 1;
    }
    (count, stalled)
}

/// A row's release may enable a lower numbered row. Rescan from the front.
/// The number of unfinished rows decreases on every successful selection.
//@ #[total]
pub fn is_safe<P: Scratch>(board: &mut P) -> bool
//@ ensures verdict { (result ≡ true) ↔ specs.deadlock.Sequence (P-Scratch.snap board.old) }
//@ ensures history { specs.deadlock.Prefix (P-Scratch.snap board.old) (P-Scratch.snap board.new) }
//@ ensures final_rows { (result ≡ true) ↔ specs.deadlock.Complete (P-Scratch.snap board.new) }
{
    let mut choice = pick(board);
    while choice.0 < board.rows() {
        board.finish(choice.0);
        choice = pick(board);
    }
    choice.1 == board.rows()
}

/// Check the tentative row before committing a real acquire. Returning
/// (false, 0) clears the request slot without touching live counts.
//@ #[total]
pub fn admit<P: Scratch>(board: &mut P, enabled: bool, _tid: u64, id: u64) -> (bool, u64)
//@ requires row { _tid < (P-Scratch.snap board.old).rows }
//@ requires trial { (P-Scratch.snap board.old).need _tid ≡ (true, id) }
//@ ensures reply { specs.deadlock.Reply (P-Scratch.snap board.old) enabled id result }
{
    if enabled && !is_safe(board) {
        (false, 0)
    } else {
        (true, id)
    }
}

/// Both detector flags change together in one kernel critical section.
//@ #[total]
pub fn configure(
    value: u64,
    mutex_ok: bool,
    sem_ok: bool,
    mutex: &mut bool,
    sem: &mut bool,
) -> u64
//@ ensures accepts { (result ≡ 0) ↔ (value ≡ 0 ⊎ (value ≡ 1 × mutex_ok ≡ true × sem_ok ≡ true)) }
//@ ensures enabled { result ≡ 0 → mutex.new ≡ eqb value 1 × sem.new ≡ eqb value 1 }
//@ ensures refused { result ≢ 0 → result + 1 ≡ 2 ^ 64 × mutex.new ≡ mutex.old × sem.new ≡ sem.old }
{
    if value > 1 || (value == 1 && (!mutex_ok || !sem_ok)) {
        return 0xffff_ffff_ffff_ffff;
    }
    *mutex = value == 1;
    *sem = value == 1;
    0
}

/// RV64 error code for a rejected mutex or semaphore request.
//@ #[total]
pub fn denial() -> u64
//@ ensures code { result + 0xdead ≡ 2 ^ 64 }
{
    0xffff_ffff_ffff_2153
}

/// Transfer one unit to the thread that receives it, including FIFO handoff.
//@ #[total]
pub fn grant(free: u64, held: u64) -> (u64, u64)
//@ requires room { 0 < free × held + 1 < 2 ^ 64 }
//@ ensures after { result.0 + 1 ≡ free × result.1 ≡ held + 1 }
{
    (free - 1, held + 1)
}

/// An up from a different thread may produce a new semaphore permit.
//@ #[total]
pub fn release(free: u64, held: u64) -> (u64, u64)
//@ requires room { free + 1 < 2 ^ 64 }
//@ ensures after { result.0 ≡ free + 1 × result.1 ≡ held - 1 }
{
    (free + 1, if held > 0 { held - 1 } else { 0 })
}

/// Validate both live ledgers against one command. A disabled or malformed
/// command skips both scans, and a failed first scan skips the second.
//@ #[total]
pub fn enable<M: Scratch, S: Scratch>(
    value: u64,
    m: &mut M,
    s: &mut S,
    mutex: &mut bool,
    sem: &mut bool,
) -> u64
//@ ensures accepts {
//@     (result ≡ 0) ↔ (value ≡ 0 ⊎
//@         (value ≡ 1 × specs.deadlock.Sequence (M-Scratch.snap m.old)
//@                    × specs.deadlock.Sequence (S-Scratch.snap s.old)))
//@ }
//@ ensures commit { result ≡ 0 → mutex.new ≡ eqb value 1 × sem.new ≡ eqb value 1 }
//@ ensures atomic { result ≢ 0 → result + 1 ≡ 2 ^ 64 × mutex.new ≡ mutex.old × sem.new ≡ sem.old }
{
    let mutex_ok = value != 1 || is_safe(m);
    let sem_ok = value != 1 || (mutex_ok && is_safe(s));
    configure(value, mutex_ok, sem_ok, mutex, sem)
}
