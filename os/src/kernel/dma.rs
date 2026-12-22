//@ #![dialect(Rust)]
//! Consecutive frame runs for the VirtIO queues, framebuffer and cursor.
//! The reference allocator leaves one frame at the top of the arena.

//@ #[total]
pub fn reserve(current: u64, end: u64, pages: u64) -> (bool, u64)
//@ ensures accepted { (result.0 ≡ true) ↔ (current + pages < end) }
//@ ensures advance { result.0 ≡ true → result.1 ≡ current + pages × result.1 < end }
//@ ensures unchanged { result.0 ≡ false → result.1 ≡ current }
{
    if current >= end || pages >= end - current {
        (false, current)
    } else {
        (true, current + pages)
    }
}

/// The last tracker in a nonempty allocation points to the lowest page.
//@ #[total]
pub fn descending(next: u64, pages: u64, i: u64) -> u64
//@ requires valid { i < pages × pages ≤ next }
//@ ensures position { result + i + 1 ≡ next }
//@ ensures inside { next - pages ≤ result × result < next }
//@ ensures base { i + 1 ≡ pages → result ≡ next - pages }
{
    (next - pages) + (pages - i - 1)
}

/// RV64 Sv39 PPNs have at most 44 bits.
//@ #[total]
pub fn physical(ppn: u64) -> u64
//@ requires range { ppn < 0x100000000000 }
//@ ensures start { result ≡ ppn * 4096 }
//@ ensures aligned { result % 4096 ≡ 0 }
{
    ppn * 4096
}

//@ #[total]
pub fn release_page(base: u64, i: u64) -> u64
//@ requires range { base + i < 0x100000000000 }
//@ ensures ascending { result ≡ base + i }
{
    base + i
}
