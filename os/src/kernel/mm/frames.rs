//@ #![dialect(Rust)]
//! Frame supply, validated user ranges and page-by-page changes.

/// Return the selected PPN and new cursor. The exclusive upper bound
/// doubles as the empty sentinel. A recycled head always wins.
//@ #[total]
pub fn select(lo: u64, cursor: u64, end: u64, head: u64) -> (u64, u64)
//@ requires bounds { lo ≤ cursor × cursor ≤ end }
//@ requires stack { head ≡ end ⊎ (lo ≤ head × head < cursor) }
//@ ensures supply { result.0 ≡ cond (ltb head end) head cursor }
//@ ensures advance { result.1 ≡ cond (eqb head end && ltb cursor end) (cursor + 1) cursor }
//@ ensures bounds { lo ≤ result.0 × result.0 ≤ end × result.1 ≤ end }
//@ ensures owned { result.0 < end → result.0 < result.1 }
//@ ensures empty { (result.0 ≡ end) ↔ (head ≡ end × cursor ≡ end) }
{
    if lo <= head && head < end {
        (head, cursor)
    } else if cursor < end {
        (cursor, cursor + 1)
    } else {
        (end, cursor)
    }
}

/// A returned frame must be issued, not already on the free list.
//@ #[total]
pub fn releasable(lo: u64, cursor: u64, ppn: u64, recycled: bool) -> bool
//@ ensures issued { (result ≡ true) ↔ (lo ≤ ppn × ppn < cursor × recycled ≡ false) }
{
    lo <= ppn && ppn < cursor && !recycled
}

/// Validate both map and unmap requests, using prot=1 for the latter.
//@ #[total]
#[allow(dead_code)] // Retained for the memory regression suite. No mmap or sbrk in ch8.
pub fn request(start: u64, len: u64, prot: u64) -> (u8, u64, u8)
//@ ensures status { result.0 ≡ specs.frames.disposition start len prot }
//@ ensures interval { result.0 ≡ 2 → result.1 ≡ specs.frames.rounded (start + len) }
//@ ensures bounded { result.0 ≡ 2 → start < result.1 × result.1 ≤ 0xffffffffffffe000 }
//@ ensures flags { result.0 ≡ 2 → result.2 ≡ 16 + prot * 2 }
{
    if start % 4096 != 0 || prot == 0 || prot > 7 {
        return (0, 0, 0);
    }
    if len == 0 {
        return (1, 0, 0);
    }
    if len > 0xffff_ffff_ffff_f000 || start > 0xffff_ffff_ffff_f000 - len {
        return (0, 0, 0);
    }
    let last = start + len + 4095;
    let end = last - last % 4096;
    if end < 0x40_0000_0000 || (start >= 0xffff_ffc0_0000_0000 && end <= 0xffff_ffff_ffff_e000) {
        (2, end, (16 + 2 * prot) as u8)
    } else {
        (0, 0, 0)
    }
}

/// Delta magnitude includes the absolute value of i32::MIN.
//@ #[total]
#[allow(dead_code)] // Retained for the memory regression suite. No mmap or sbrk in ch8.
pub fn adjust(bottom: u64, old: u64, decrease: bool, amount: u64) -> (bool, u64)
//@ requires heap { bottom ≤ old × old < 0x4000000000 }
//@ requires delta { amount ≤ 0x80000000 }
//@ ensures bounds { bottom ≤ result.1 × result.1 < 0x4000000000 }
//@ ensures shrink { decrease ≡ true → result.0 ≡ leb (bottom + amount) old }
//@ ensures grow { decrease ≡ false → result.0 ≡ ltb (old + amount) 0x4000000000 }
//@ ensures update { result.0 ≡ true → result.1 ≡ cond decrease (old - amount) (old + amount) }
//@ ensures refused { result.0 ≡ false → result.1 ≡ old }
{
    if decrease {
        if amount > old - bottom {
            (false, old)
        } else {
            (true, old - amount)
        }
    } else if old + amount < 0x40_0000_0000 {
        (true, old + amount)
    } else {
        (false, old)
    }
}

/// Only a full anonymous mapping is eligible for explicit removal.
//@ #[total]
pub fn removable(anonymous: bool, a: u64, b: u64, start: u64, end: u64) -> bool
//@ ensures matches { (result ≡ true) ↔ (anonymous ≡ true × a ≡ start × b ≡ end × start < end) }
{
    anonymous && a == start && b == end && start < end
}

use crate::hal::frames::{Fresh, Pages};

/// Initialize every byte of the returned frame.
//@ #[total]
pub fn clear<P: Fresh>(port: &mut P)
//@ ensures stable { P-Fresh.watch port.new ≡ P-Fresh.watch port.old }
//@ ensures cleared { P-Fresh.byte port.new ≡ specs.frames.changed 0 4096 (P-Fresh.watch port.old) (P-Fresh.byte port.old) 0 }
{
    let mut offset: u64 = 0;
    while offset < 4096 {
        port.clear_byte(offset);
        offset += 1;
    }
}

/// Prepare a prefix before publishing an area. An uninstalled frame is returned immediately.
/// Result is the first uninstalled VPN, or end on complete success.
//@ #[total]
pub fn map<P: Pages>(port: &mut P, start: u64, end: u64, flags: u8) -> u64
//@ requires range { start ≤ end × end ≤ 0x8000000 }
//@ requires idle { P-Pages.cursor port.old ≡ start × P-Pages.staged port.old ≡ false × P-Pages.tables port.old ≡ 0 × P-Pages.live port.old ≡ 0 }
//@ ensures progress { start ≤ result × result ≤ end × P-Pages.cursor port.new ≡ result }
//@ ensures claimed { P-Pages.staged port.new ≡ false × P-Pages.live port.new ≡ result - start }
//@ ensures table_frames { P-Pages.tables port.new ≤ 2 * (result - start) + cond (eqb result end) 0 1 }
//@ ensures stable { P-Pages.watch port.new ≡ P-Pages.watch port.old }
//@ ensures prefix { P-Pages.flags port.new ≡ specs.frames.changed start result (P-Pages.watch port.old) (P-Pages.flags port.old) (bit_or flags 1) }
{
    let mut vpn = start;
    while vpn < end {
        if !port.reserve(vpn) {
            return vpn;
        }
        if !port.install(vpn, flags | 1) {
            port.cancel(vpn);
            return vpn;
        }
        vpn += 1;
    }
    end
}

/// Remove complete areas and heap suffixes in VPN order. Intermediate
/// page-table frames remain owned by the page table.
//@ #[total]
pub fn unmap<P: Pages>(port: &mut P, start: u64, end: u64)
//@ requires range { start ≤ end × end ≤ 0x8000000 }
//@ requires idle { P-Pages.staged port.old ≡ false × P-Pages.live port.old ≡ end - start }
//@ ensures complete { P-Pages.live port.new ≡ 0 × P-Pages.staged port.new ≡ false }
//@ ensures stable { P-Pages.watch port.new ≡ P-Pages.watch port.old × P-Pages.tables port.new ≡ P-Pages.tables port.old }
//@ ensures revoked { P-Pages.flags port.new ≡ specs.frames.changed start end (P-Pages.watch port.old) (P-Pages.flags port.old) 0 }
{
    let mut vpn = start;
    while vpn < end {
        port.clear_leaf(vpn);
        port.release(vpn);
        vpn += 1;
    }
}

/// Inspect every leaf before changing an area. Return the first conflict
/// or end. Existence of a leaf slot alone does not imply validity.
//@ #[total]
pub fn inspect<P: crate::hal::frames::LeafView>(
    view: &P,
    start: u64,
    end: u64,
    required: bool,
) -> u64
//@ requires range { start ≤ end × end ≤ 0x8000000 }
//@ ensures bounds { start ≤ result × result ≤ end }
//@ ensures checked { specs.frames.Matches (P-LeafView.present view.now) start result required }
//@ ensures conflict { result < end → (P-LeafView.present view.now result ≡ required → ⊥) }
{
    let mut vpn = start;
    while vpn < end {
        if view.valid(vpn) != required {
            return vpn;
        }
        vpn += 1;
    }
    end
}

/// Preflight before allocating. 0 = conflict, 1 = allocation failure,
/// 2 = successfully installed. Only the last outcome publishes an area.
/// Failed requests may leave intermediate page tables, never data frames.
//@ #[total]
pub fn publish<P: Pages + crate::hal::frames::LeafView>(
    port: &mut P,
    start: u64,
    end: u64,
    flags: u8,
) -> (u8, u64)
//@ requires range { start ≤ end × end ≤ 0x8000000 }
//@ requires idle { P-Pages.cursor port.old ≡ start × P-Pages.staged port.old ≡ false × P-Pages.tables port.old ≡ 0 × P-Pages.live port.old ≡ 0 }
//@ ensures status { result.0 ≤ 2 × start ≤ result.1 × result.1 ≤ end }
//@ ensures conflict { result.0 ≡ 0 → port.old ≡ port.new × result.1 < end × P-LeafView.present port.old result.1 ≡ true }
//@ ensures checked { 0 < result.0 → specs.frames.Matches (P-LeafView.present port.old) start end false }
//@ ensures stable { P-Pages.watch port.new ≡ P-Pages.watch port.old × P-Pages.staged port.new ≡ false }
//@ ensures rollback { result.0 ≡ 1 → result.1 < end × P-Pages.flags port.new ≡ specs.frames.changed start result.1 (P-Pages.watch port.old) (P-Pages.flags port.old) 0 }
//@ ensures complete { result.0 ≡ 2 → result.1 ≡ end × P-Pages.cursor port.new ≡ end × P-Pages.flags port.new ≡ specs.frames.changed start end (P-Pages.watch port.old) (P-Pages.flags port.old) (bit_or flags 1) }
//@ ensures data { P-Pages.live port.new ≡ cond (eqb result.0 2) (end - start) 0 }
//@ ensures tables { P-Pages.tables port.new ≤ 2 * (result.1 - start) + cond (eqb result.0 1) 1 0 }
{
    let conflict = inspect(port, start, end, false);
    if conflict < end {
        return (0, conflict);
    }
    let stop = map(port, start, end, flags);
    if stop < end {
        unmap(port, start, stop);
        (1, stop)
    } else {
        (2, stop)
    }
}

/// Missing or invalid leaves reject the entire withdrawal.
//@ #[total]
pub fn withdraw<P: Pages + crate::hal::frames::LeafView>(
    port: &mut P,
    start: u64,
    end: u64,
) -> bool
//@ requires range { start ≤ end × end ≤ 0x8000000 }
//@ requires idle { P-Pages.staged port.old ≡ false × P-Pages.live port.old ≡ end - start }
//@ ensures absent { result ≡ false → port.old ≡ port.new }
//@ ensures checked { result ≡ true → specs.frames.Matches (P-LeafView.present port.old) start end true }
//@ ensures complete { result ≡ true → P-Pages.live port.new ≡ 0 × P-Pages.staged port.new ≡ false }
//@ ensures revoked { result ≡ true → P-Pages.flags port.new ≡ specs.frames.changed start end (P-Pages.watch port.old) (P-Pages.flags port.old) 0 }
{
    if inspect(port, start, end, true) < end {
        return false;
    }
    unmap(port, start, end);
    true
}

/// Report the old break only after the page operation succeeds.
//@ #[total]
#[allow(dead_code)] // Retained for the memory regression suite. No mmap or sbrk in ch8.
pub fn commit(old: u64, requested: u64, success: bool) -> (u64, u64)
//@ ensures stored { result.0 ≡ cond success requested old }
//@ ensures reported { result.1 ≡ cond success old 0xffffffffffffffff }
{
    if success {
        (requested, old)
    } else {
        (old, 0xffff_ffff_ffff_ffff)
    }
}

/// Duplicate one private area before publishing the child. The caller
/// allocates a fresh destination and leaves the parent suspended. Even a
/// faulty adapter supplying equal PPNs cannot trigger a self-copy.
//@ #[total]
pub fn duplicate<P: crate::hal::frames::Copies>(port: &mut P, start: u64, end: u64) -> u64
//@ requires range { start ≤ end × end ≤ 0x8000000 }
//@ ensures stop { start ≤ result × result ≤ end }
//@ ensures stable { P-Copies.watch port.new ≡ P-Copies.watch port.old × P-Copies.src port.new ≡ P-Copies.src port.old × P-Copies.dst port.new ≡ P-Copies.dst port.old }
//@ ensures immutable { P-Copies.source port.new ≡ P-Copies.source port.old }
//@ ensures copied { P-Copies.byte port.new ≡ specs.frames.changed start result (P-Copies.watch port.old) (P-Copies.byte port.old) (P-Copies.source port.old) }
//@ ensures private { start ≤ P-Copies.watch port.old → P-Copies.watch port.old < result → P-Copies.src port.old ≡ P-Copies.dst port.old → ⊥ }
//@ ensures alias { result < end → P-Copies.watch port.old ≡ result → P-Copies.src port.old ≡ P-Copies.dst port.old }
{
    let mut vpn = start;
    while vpn < end {
        let pair = port.frames(vpn);
        if pair.0 == pair.1 {
            return vpn;
        }
        port.copy(vpn, pair.0, pair.1);
        vpn += 1;
    }
    end
}

/// The page-transfer adapter reuses the shared ELF copy loop with a full page.
//@ #[total]
pub fn copy_page<P: crate::hal::elf::Page>(page: &mut P)
//@ requires size { P-Page.size page.old ≡ 4096 }
//@ ensures immutable { P-Page.watch page.new ≡ P-Page.watch page.old × P-Page.source page.new ≡ P-Page.source page.old }
//@ ensures copied { P-Page.byte page.new ≡ specs.frames.changed 0 4096 (P-Page.watch page.old) (P-Page.byte page.old) (P-Page.source page.old) }
{
    super::elf::load(page, 4096);
}
