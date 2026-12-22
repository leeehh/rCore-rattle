//@ #![dialect(Rust)]

//! Byte-wise BSS clearing. The board supplies the exclusive region and performs the store.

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

/// Request exactly one zero store per address before logging starts.
//@ #[total]
pub fn clear<P: crate::hal::Platform>(port: &mut P, start: u64, end: u64)
//@ requires fresh { P-Platform.phase port.old ≡ specs.cold }
//@ requires bounds { start ≤ end }
//@ requires position { P-Platform.next port.old ≡ start }
//@ requires region { P-Platform.limit port.old ≡ end }
//@ ensures fresh { P-Platform.phase port.new ≡ specs.cold }
//@ ensures config { P-Platform.pending port.new ≡ P-Platform.pending port.old }
//@ ensures observer { P-Platform.watch port.new ≡ P-Platform.watch port.old }
//@ ensures memory {
//@     P-Platform.byte port.new ≡ specs.cleared start end (P-Platform.watch port.old) (P-Platform.byte port.old)
//@ }
//@ ensures done { P-Platform.next port.new ≡ end }
//@ ensures same { P-Platform.limit port.new ≡ end }
{
    let count = clear_len(start, end);
    let mut offset: u64 = 0;
    while offset < count {
        let address = byte_at(start, end, offset);
        port.write(address, 0);
        offset += 1;
    }
}
