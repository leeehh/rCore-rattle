//@ #![dialect(Rust)]
//! Encodings and updates of a single RV64 Sv39 slot. The caller exclusively
//! owns the slot and any new frame and holds the tree stable during the edit.

/// A page-table root with MODE=Sv39, ASID=0.
//@ #[total]
pub fn token(root: u64) -> u64
//@ requires physical { root < 2 ^ 44 }
//@ ensures mode { result / (2 ^ 60) ≡ 8 }
//@ ensures packed { result ≡ 0x8000000000000000 + root }
//@ ensures root { result % (2 ^ 44) ≡ root }
{
    0x8000_0000_0000_0000 + root
}

//@ #[total]
pub fn encode(page: u64, flags: u8) -> u64
//@ requires physical { page < 2 ^ 44 }
//@ ensures packed { result ≡ page * 1024 + flags }
//@ ensures readback { specs.walk.ppn result ≡ page × result % 1024 ≡ flags }
//@ ensures reserved { result < 2 ^ 54 }
{
    (page << 10) + flags as u64
}

/// Physical frame number of a PTE, dropping flags and reserved bits.
//@ #[total]
pub fn ppn(pte: u64) -> u64
//@ ensures frame { result ≡ specs.walk.ppn pte × result < 2 ^ 44 }
{
    (pte >> 10) % 0x1000_0000_0000
}

/// The satp mode and ASID are not part of the physical page number.
//@ #[total]
pub fn root(satp: u64) -> u64
//@ ensures frame { result ≡ satp % (2 ^ 44) × result < 2 ^ 44 }
{
    satp % 0x1000_0000_0000
}

//@ #[total]
pub fn flags(word: u64) -> u8
//@ ensures bits { result ≡ word % 256 }
{
    word as u8
}

/// An existing valid entry is never overwritten, even by a request to map
/// the same frame. This applies to both newly linked tables and data pages.
//@ #[total]
pub fn publish(word: &mut u64, page: u64, flags: u8) -> bool
//@ requires physical { page < 2 ^ 44 }
//@ ensures accepted { (result ≡ true) ↔ (word.old % 2 ≡ 0) }
//@ ensures conflict { result ≡ false → word.new ≡ word.old }
//@ ensures target { result ≡ true → specs.walk.ppn word.new ≡ page }
//@ ensures permissions { result ≡ true → word.new % 1024 ≡ bit_or flags 1 }
//@ ensures valid { result ≡ true → word.new % 2 ≡ 1 × word.new < 2 ^ 54 }
{
    if *word % 2 != 0 {
        return false;
    }
    *word = encode(page, flags | 1);
    true
}

/// Leave an absent slot untouched. Clear all bits of a valid slot.
//@ #[total]
pub fn revoke(word: &mut u64) -> bool
//@ ensures accepted { (result ≡ true) ↔ (word.old % 2 ≡ 1) }
//@ ensures erased { result ≡ true → word.new ≡ 0 }
//@ ensures absent { result ≡ false → word.new ≡ word.old }
{
    if *word % 2 == 0 {
        return false;
    }
    *word = 0;
    true
}
