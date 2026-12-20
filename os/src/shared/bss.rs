//@ #![dialect(Rust)]

//! Address plan for byte-wise BSS clearing, independent of linker symbols and stores.

/// Number of bytes in `[start, end)`. Reversed bounds describe an empty window.
/// Use primitive arithmetic here because the verification crate has no core methods.
#[allow(clippy::implicit_saturating_sub)]
//@ #[total]
pub fn clear_len(start: u64, end: u64) -> u64
//@ ensures ordered { start ≤ end → start + result ≡ end }
//@ ensures empty { end ≤ start → result ≡ 0 }
//@ ensures offsets { (i : ℕ) → (i < result) ↔ (start + i < end) }
//@ ensures covers {
//@     (a : ℕ) → start ≤ a → a < end → (a - start < result) × (start + (a - start) ≡ a)
//@ }
{
    if start < end {
        end - start
    } else {
        0
    }
}

/// Return the byte address for a valid offset or the exclusive end sentinel.
/// Only iterate offsets below `clear_len(start, end)` when issuing stores.
//@ #[total]
pub fn byte_at(start: u64, end: u64, offset: u64) -> u64
//@ ensures address { start + offset < end → result ≡ start + offset }
//@ ensures inside { start + offset < end → (start ≤ result) × (result < end) }
//@ ensures unique { start + offset < end → result - start ≡ offset }
//@ ensures outside { end ≤ start + offset → result ≡ end }
{
    if offset < clear_len(start, end) {
        start + offset
    } else {
        end
    }
}
