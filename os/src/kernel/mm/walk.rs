//@ #![dialect(Rust)]
//! Sv39 translation for a stable tree of 4 KiB mappings.
use crate::hal::walk::PhysMem;
use crate::kernel::mm::pte;

/// Extend a 39-bit address. A canonical RV64 address is already extended.
//@ #[total]
pub fn extend(va: u64) -> u64
//@ ensures low { result % 0x8000000000 ≡ va % 0x8000000000 }
//@ ensures signed { va < 2 ^ 39 → specs.walk.canonical result ≡ true }
//@ ensures round_trip { specs.walk.canonical va ≡ true → result ≡ va }
{
    if va < 0x40_0000_0000 {
        va
    } else {
        va % 0x80_0000_0000 + 0xffff_ff80_0000_0000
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

/// Locate the leaf slot, not the mapped data page. The kernel creates only
/// non-leaf links above the last level. It uses 4 KiB pages throughout.
//@ #[total]
pub fn slot<P: PhysMem>(mem: &P, root: u64, va: u64) -> (bool, u64, u64)
//@ requires physical { root < 2 ^ 44 }
//@ ensures exact { result ≡ specs.walk.slot (P-PhysMem.words mem.now) root va }
//@ ensures bounds { result.1 < 2 ^ 44 × result.2 < 512 }
{
    let idx = indices(va);
    let first = mem.read_pte(root, idx.0);
    if first % 2 == 0 {
        return (false, 0, 0);
    }
    let next = mem.read_pte(pte::ppn(first), idx.1);
    if next % 2 == 0 {
        return (false, 0, 0);
    }
    (true, pte::ppn(next), idx.2)
}

/// A present leaf slot may contain an invalid PTE, e.g. immediately after unmap.
//@ #[total]
pub fn lookup<P: PhysMem>(mem: &P, root: u64, va: u64) -> (bool, u64)
//@ requires physical { root < 2 ^ 44 }
//@ ensures exact { result ≡ specs.walk.lookup (P-PhysMem.words mem.now) root va }
{
    let leaf = slot(mem, root, va);
    if !leaf.0 {
        return (false, 0);
    }
    (true, mem.read_pte(leaf.1, leaf.2))
}

/// Chapter 9 callers supply mapped addresses. This preserves the reference
/// raw lookup semantics and performs no leaf permission or validity check.
//@ #[total]
pub fn translate_va<P: PhysMem>(mem: &P, root: u64, va: u64) -> (bool, u64)
//@ requires physical { root < 2 ^ 44 }
//@ ensures exact { result ≡ specs.walk.translate (P-PhysMem.words mem.now) root va }
//@ ensures offset { result.0 ≡ true → result.1 % 4096 ≡ va % 4096 }
//@ ensures bound { result.1 < 2 ^ 56 }
{
    let leaf = lookup(mem, root, va);
    if !leaf.0 {
        return (false, 0);
    }
    (true, pte::ppn(leaf.1) * 4096 + va % 4096)
}
