//@ #![dialect(Rust)]
//! The first free slot is reused even when it used to be a standard stream.
use crate::hal::fs::{CloneTable, Table};

//@ #[total]
pub fn first<T: Table>(table: &T) -> u64
//@ ensures bound { result ≤ T-Table.count table.now }
//@ ensures free { result < T-Table.count table.now → T-Table.slots table.now result ≡ 0 }
//@ ensures minimal { (i : ℕ) → i < result → T-Table.slots table.now i ≡ 0 → ⊥ }
{
    let size = table.len();
    let mut i = 0u64;
    while i < size {
        if !table.occupied(i) {
            return i;
        }
        i += 1;
    }
    size
}

//@ #[total]
pub fn publish<T: Table>(table: &mut T) -> u64
//@ requires capacity { T-Table.count table.old < 0xffff_ffff_ffff_ffff }
//@ requires fresh { 0 < T-Table.pending table.old }
//@ ensures next { T-Table.pending table.new ≡ T-Table.queued table.old }
//@ ensures valid { result < T-Table.count table.new × T-Table.slots table.new result ≡ T-Table.pending table.old }
//@ ensures size { T-Table.count table.new ≡ cond (eqb result (T-Table.count table.old)) (result + 1) (T-Table.count table.old) }
//@ ensures free { result ≤ T-Table.count table.old × (result < T-Table.count table.old → T-Table.slots table.old result ≡ 0) }
//@ ensures minimal { (i : ℕ) → i < result → T-Table.slots table.old i ≡ 0 → ⊥ }
//@ ensures rest { (i : ℕ) → i < T-Table.count table.old → (i ≡ result → ⊥) → T-Table.slots table.new i ≡ T-Table.slots table.old i }
{
    let slot = first(table);
    table.install(slot);
    slot
}

//@ #[total]
pub fn close<T: Table>(table: &mut T, fd: u64) -> bool
//@ ensures ok { (result ≡ true) ↔ (fd < T-Table.count table.old × (T-Table.slots table.old fd ≡ 0 → ⊥)) }
//@ ensures denied { result ≡ false → table.new ≡ table.old }
//@ ensures size { T-Table.count table.new ≡ T-Table.count table.old }
//@ ensures effect { result ≡ true → (i : ℕ) → i < T-Table.count table.old → T-Table.slots table.new i ≡ cond (eqb fd i) 0 (T-Table.slots table.old i) }
{
    if fd >= table.len() || !table.occupied(fd) {
        return false;
    }
    table.remove(fd);
    true
}

//@ #[total]
pub fn inherit<T: CloneTable>(table: &mut T)
//@ requires empty { T-CloneTable.built table.old ≡ 0 }
//@ ensures size { T-CloneTable.built table.new ≡ T-CloneTable.count table.old }
//@ ensures same { T-CloneTable.source table.new ≡ T-CloneTable.source table.old }
//@ ensures sharing { (i : ℕ) → i < T-CloneTable.count table.old → T-CloneTable.target table.new i ≡ T-CloneTable.source table.old i }
{
    let size = table.len();
    let mut i = 0u64;
    while i < size {
        table.append(i);
        i += 1;
    }
}

//@ #[total]
pub fn release<T: Table>(table: &mut T)
//@ ensures empty { T-Table.count table.new ≡ 0 }
{
    table.clear();
}

/// The adapter stages the same Arc as the source slot (or None on a miss).
//@ #[total]
pub fn duplicate<T: Table>(table: &mut T, fd: u64) -> u64
//@ requires space { T-Table.count table.old < 0xffff_ffff_ffff_ffff }
//@ requires staged { fd < T-Table.count table.old → T-Table.pending table.old ≡ T-Table.slots table.old fd }
//@ ensures found { (result < 0xffff_ffff_ffff_ffff) ↔ (fd < T-Table.count table.old × (T-Table.slots table.old fd ≡ 0 → ⊥)) }
//@ ensures denied { result ≡ 0xffff_ffff_ffff_ffff → table.new ≡ table.old }
//@ ensures retained { T-Table.count table.old ≤ T-Table.count table.new }
//@ ensures shared { result < 0xffff_ffff_ffff_ffff → result ≢ fd × result < T-Table.count table.new × T-Table.slots table.new result ≡ T-Table.slots table.old fd }
//@ ensures minimal { (i : ℕ) → i < result → result < 0xffff_ffff_ffff_ffff → T-Table.slots table.old i ≡ 0 → ⊥ }
//@ ensures rest { (i : ℕ) → i < T-Table.count table.old → i ≢ result → T-Table.slots table.new i ≡ T-Table.slots table.old i }
{
    if fd >= table.len() || !table.occupied(fd) {
        return 0xffff_ffff_ffff_ffff;
    }
    publish(table)
}
