//@ #![dialect(Rust)]
//! The first free slot is reused even when it used to be a standard stream.
use crate::hal::fs::Table;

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
