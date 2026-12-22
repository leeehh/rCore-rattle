//@ #![dialect(Rust)]
//! The chapter loader accepts ordered, page-aligned PT_LOAD segments.
//! Keep space for a guard and a two-page stack below the Sv39 low-half limit.

use crate::hal::elf::Page;

/// Reject malformed lengths before adding them to an address or file offset.
//@ #[total]
pub fn accepts(previous: u64, va: u64, size: u64, file: u64, offset: u64, length: u64) -> bool
//@ ensures legal {
//@     (result ≡ true) ↔ (previous ≤ va × va % 4096 ≡ 0 × 0 < size × file ≤ size
//@                     × va + size ≤ 0x3fffffc000 × offset + file ≤ length)
//@ }
{
    previous <= va
        && va % 4096 == 0
        && size > 0
        && file <= size
        && va <= 0x3f_ffff_c000
        && size <= 0x3f_ffff_c000 - va
        && offset <= length
        && file <= length - offset
}

/// Convert the ELF flags to the U/R/W/X bits used by MapArea.
//@ #[total]
pub fn permissions(read: bool, write: bool, execute: bool) -> u8
//@ ensures bits { result ≡ 16 + cond read 2 0 + cond write 4 0 + cond execute 8 0 }
//@ ensures user { bit_and result 16 ≡ 16 }
//@ ensures exec { (bit_and result 8 ≡ 8) ↔ (execute ≡ true) }
{
    let mut flags = 16u8;
    if read {
        flags += 2;
    }
    if write {
        flags += 4;
    }
    if execute {
        flags += 8;
    }
    flags
}

//@ #[total]
pub fn covers_entry(executable: bool, va: u64, end: u64, entry: u64) -> bool
//@ ensures executable { (result ≡ true) ↔ (executable ≡ true × va ≤ entry × entry < end) }
{
    executable && va <= entry && entry < end
}

/// Return (first page after image, bottom of user stack, initial sp and brk).
//@ #[total]
pub fn layout(end: u64) -> (u64, u64, u64)
//@ requires low { end ≤ 0x3fffffc000 }
//@ ensures rounded { end ≤ result.0 × result.0 < end + 4096 × result.0 % 4096 ≡ 0 }
//@ ensures guard { result.1 ≡ result.0 + 4096 }
//@ ensures stack { result.2 ≡ result.1 + 8192 × result.2 < 0x4000000000 }
{
    let last = end + 4095;
    let guard = last - last % 4096;
    (guard, guard + 4096, guard + 12288)
}

/// Copy a prefix and zero the rest of a freshly installed user page.
//@ #[total]
pub fn load<P: Page>(page: &mut P, size: u64)
//@ requires length { size ≡ P-Page.size page.old × size ≤ 4096 }
//@ ensures immutable { P-Page.watch page.new ≡ P-Page.watch page.old × P-Page.source page.new ≡ P-Page.source page.old }
//@ ensures bytes { P-Page.byte page.new ≡ specs.elf.loaded 4096 size (P-Page.watch page.old) (P-Page.source page.old) (P-Page.byte page.old) }
{
    let mut offset = 0u64;
    while offset < 4096 {
        let value = if offset < size { page.read(offset) } else { 0 };
        page.write(offset, value);
        offset += 1;
    }
}
