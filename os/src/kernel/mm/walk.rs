//@ #![dialect(Rust)]
//! Sv39 translation for a stable tree of 4 KiB mappings.
use crate::hal::walk::PhysMem;

/// The upper 25 bits must all equal bit 38.
//@ #[total]
pub fn canonical(va: u64) -> bool
//@ ensures valid { result ≡ specs.walk.canonical va }
{
    va < 0x40_0000_0000 || va >= 0xffff_ffc0_0000_0000
}

/// Sign-extend a 39-bit virtual address without preserving stray high bits.
//@ #[total]
pub fn extend(va: u64) -> u64
//@ ensures low { result % 0x8000000000 ≡ va % 0x8000000000 }
//@ ensures signed { result < 0x4000000000 ⊎ 0xffffffc000000000 ≤ result }
//@ ensures round_trip { (specs.walk.canonical va ≡ true) ↔ (result ≡ va) }
{
    let low = va % 0x80_0000_0000;
    if low < 0x40_0000_0000 {
        low
    } else {
        low + 0xffff_ff80_0000_0000
    }
}

/// Ceiling division for all addresses, including zero.
//@ #[total]
pub fn ceil(addr: u64) -> u64
//@ ensures rounded { addr ≤ result * 4096 × result * 4096 < addr + 4096 }
{
    let pages = addr / 4096;
    if addr % 4096 == 0 {
        pages
    } else {
        pages + 1
    }
}

/// The three indices are ordered root to leaf.
//@ #[total]
pub fn indices(va: u64) -> (u64, u64, u64)
//@ ensures fields {
//@     result.0 ≡ (va / 0x40000000) % 512 × result.1 ≡ (va / 0x200000) % 512
//@       × result.2 ≡ (va / 4096) % 512
//@ }
//@ ensures bounds { result.0 < 512 × result.1 < 512 × result.2 < 512 }
//@ ensures rebuild {
//@     va % 0x8000000000 ≡ result.0 * 0x40000000 + result.1 * 0x200000 + result.2 * 4096 + va % 4096
//@ }
{
    ((va >> 30) % 512, (va >> 21) % 512, (va >> 12) % 512)
}

/// Physical frame number of a PTE, dropping flags and reserved bits.
//@ #[total]
pub fn ppn(pte: u64) -> u64
//@ ensures frame { result ≡ specs.walk.ppn pte × result < 2 ^ 44 }
{
    (pte >> 10) % 0x1000_0000_0000
}

/// Return whether the leaf slot exists, even when the leaf itself is empty.
//@ #[total]
pub fn lookup<P: PhysMem>(mem: &P, root: u64, va: u64) -> (bool, u64)
//@ ensures exact { result ≡ specs.walk.lookup (P-PhysMem.words mem.now) root va }
{
    let idx = indices(va);
    let first = mem.read_pte(root, idx.0);
    if first % 2 == 0 {
        return (false, 0);
    }
    let next = mem.read_pte(ppn(first), idx.1);
    if next % 2 == 0 {
        return (false, 0);
    }
    (true, mem.read_pte(ppn(next), idx.2))
}

/// Require V, U, and every requested flag.
//@ #[total]
pub fn soft_leaf(pte: u64, need: u8) -> bool
//@ ensures mask { result ≡ specs.walk.soft pte need }
{
    let mask = 17 | (need as u64);
    pte & mask == mask
}

/// The CPU additionally rejects W without R, and reserved high bits.
/// Access requests are encoded as R=2, W=4 or X=8.
#[allow(dead_code)]
//@ #[total]
pub fn hw_leaf(pte: u64, need: u8) -> bool
//@ requires access { (need ≡ 2) ⊎ (need ≡ 4) ⊎ (need ≡ 8) }
//@ ensures leaf { result ≡ specs.walk.hardware pte need }
{
    soft_leaf(pte, need) && pte < 0x40_0000_0000_0000 && pte & 6 != 4
}

/// Translate a user byte for access by the kernel via the direct map.
//@ #[total]
pub fn translate_user<P: PhysMem>(mem: &P, root: u64, va: u64, need: u8) -> (bool, u64)
//@ ensures address { result ≡ specs.walk.translate (P-PhysMem.words mem.now) root va need }
//@ ensures offset { result.0 ≡ true → result.1 % 4096 ≡ va % 4096 }
//@ ensures bound { result.1 < 2 ^ 56 }
{
    if !canonical(va) {
        return (false, 0);
    }
    let slot = lookup(mem, root, va);
    if !slot.0 || !soft_leaf(slot.1, need) {
        return (false, 0);
    }
    (true, ppn(slot.1) * 4096 + va % 4096)
}

/// Longest prefix fitting in the first page.
//@ #[total]
pub fn span(va: u64, len: u64) -> u64
//@ ensures length { result ≡ specs.walk.span va len }
//@ ensures fits { result ≤ len × va % 4096 + result ≤ 4096 }
//@ ensures next { result < len → va % 4096 + result ≡ 4096 }
//@ ensures progress { 0 < len → 0 < result }
{
    let space = 4096 - va % 4096;
    if len < space {
        len
    } else {
        space
    }
}

/// Validate all destination pages before sampling time or storing any byte.
/// The plan contains success, first PA, first length, and optional second PA.
//@ #[total]
pub fn write_plan<P: PhysMem>(mem: &P, root: u64, va: u64, len: u64) -> (bool, u64, u64, u64)
//@ requires size { 0 < len × len ≤ 16 }
//@ ensures plan { result ≡ specs.walk.plan (P-PhysMem.words mem.now) root va len }
//@ ensures bounds { result.1 < 2 ^ 56 × result.2 ≤ len × result.3 < 2 ^ 56 }
//@ ensures nonempty { result.0 ≡ true → 0 < result.2 }
{
    if va > 0xffff_ffff_ffff_ffff - len {
        return (false, 0, 0, 0);
    }
    let first = translate_user(mem, root, va, 4);
    if !first.0 {
        return (false, 0, 0, 0);
    }
    let n = span(va, len);
    if n == len {
        return (true, first.1, len, 0);
    }
    let last = translate_user(mem, root, va + n, 4);
    if !last.0 {
        return (false, 0, 0, 0);
    }
    (true, first.1, n, last.1)
}

use crate::hal::walk::UserBytes;

/// The two copies need not be adjacent in physical memory.
//@ #[total]
pub fn get_time<P: PhysMem, B: UserBytes>(mem: &P, bytes: &mut B, root: u64, va: u64) -> u64
//@ ensures fixed { B-UserBytes.watch bytes.new ≡ B-UserBytes.watch bytes.old }
//@ ensures status { result ≡ specs.walk.status (specs.walk.plan (P-PhysMem.words mem.now) root va 16).0 }
//@ ensures effect {
//@     B-UserBytes.byte bytes.new ≡ specs.walk.write_time (specs.walk.plan (P-PhysMem.words mem.now) root va 16)
//@         (B-UserBytes.micros bytes.old) (B-UserBytes.watch bytes.old) (B-UserBytes.byte bytes.old)
//@ }
//@ ensures rejected { result ≡ 0xffff_ffff_ffff_ffff → bytes.new ≡ bytes.old }
{
    let p = write_plan(mem, root, va, 16);
    if !p.0 {
        return 0xffff_ffff_ffff_ffff;
    }
    let us = bytes.sample_us();
    let sec = us / 1_000_000;
    let usec = us % 1_000_000;
    bytes.copy_le(p.1, 0, p.2, sec, usec);
    if p.2 < 16 {
        bytes.copy_le(p.3, p.2, 16 - p.2, sec, usec);
    }
    0
}

/// Access one user byte through the current task's page table.
//@ #[total]
pub fn access_byte<P: PhysMem, B: UserBytes>(
    mem: &P,
    bytes: &mut B,
    root: u64,
    write: bool,
    va: u64,
    value: u64,
) -> u64
//@ ensures fixed { B-UserBytes.watch bytes.new ≡ B-UserBytes.watch bytes.old }
//@ ensures status {
//@     result ≡ specs.walk.byte_result (specs.walk.byte_pa (P-PhysMem.words mem.now) root write va) write
//@         (B-UserBytes.watch bytes.old) (B-UserBytes.byte bytes.old) (B-UserBytes.other bytes.old)
//@ }
//@ ensures effect {
//@     B-UserBytes.byte bytes.new ≡ specs.walk.byte_effect (specs.walk.byte_pa (P-PhysMem.words mem.now) root write va)
//@         write value (B-UserBytes.watch bytes.old) (B-UserBytes.byte bytes.old)
//@ }
//@ ensures rejected { result ≡ 0xffff_ffff_ffff_ffff → bytes.new ≡ bytes.old }
{
    let need = if write { 4 } else { 2 };
    let pa = translate_user(mem, root, va, need);
    if !pa.0 {
        return 0xffff_ffff_ffff_ffff;
    }
    if write {
        bytes.write_user_byte(pa.1, value as u8);
        0
    } else {
        bytes.read_user_byte(pa.1) as u64
    }
}

/// Preflight the entire buffer before performing any I/O.
//@ #[total]
pub fn accessible<P: PhysMem>(mem: &P, root: u64, va: u64, len: u64, need: u8) -> bool
//@ ensures covered {
//@     (result ≡ true) ↔ (va + len < 2 ^ 64 × specs.walk.Accessible need (P-PhysMem.words mem.now) root va (va + len))
//@ }
{
    if va > 0xffff_ffff_ffff_ffff - len {
        return false;
    }
    let end = va + len;
    let mut cursor = va;
    while cursor < end {
        let piece = translate_user(mem, root, cursor, need);
        if !piece.0 {
            return false;
        }
        cursor += span(cursor, end - cursor);
    }
    true
}

//@ #[total]
pub fn readable<P: PhysMem>(mem: &P, root: u64, va: u64, len: u64) -> bool
//@ ensures covered {
//@     (result ≡ true) ↔ (va + len < 2 ^ 64 × specs.walk.Readable (P-PhysMem.words mem.now) root va (va + len))
//@ }
{
    accessible(mem, root, va, len, 2)
}

/// Only emit fragments after all pages have passed the permission check.
//@ #[total]
pub fn write<P: PhysMem, O: crate::hal::walk::Output>(
    mem: &P,
    out: &mut O,
    root: u64,
    va: u64,
    len: u64,
) -> bool
//@ requires empty { O-Output.count out.old ≡ 0 }
//@ ensures accepted {
//@     (result ≡ true) ↔ (va + len < 2 ^ 64 × specs.walk.Readable (P-PhysMem.words mem.now) root va (va + len))
//@ }
//@ ensures rejected { result ≡ false → out.new ≡ out.old }
//@ ensures size { result ≡ true → O-Output.count out.new ≡ len }
//@ ensures fixed { O-Output.watch out.new ≡ O-Output.watch out.old }
//@ ensures source {
//@     result ≡ true → O-Output.watch out.old < len →
//@     specs.walk.translate (P-PhysMem.words mem.now) root (va + O-Output.watch out.old) 2
//@       ≡ (true, O-Output.source out.new)
//@ }
{
    if !readable(mem, root, va, len) {
        return false;
    }
    let end = va + len;
    let mut cursor = va;
    while cursor < end {
        let piece = translate_user(mem, root, cursor, 2);
        if !piece.0 {
            return false;
        }
        let n = span(cursor, end - cursor);
        out.fragment(piece.1, n);
        cursor += n;
    }
    true
}
