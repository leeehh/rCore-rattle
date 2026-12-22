//@ #![dialect(Rust)]
//! The occupied length distinguishes a full ring from an empty one when
//! the tail wraps to the head. Each successful step moves one byte.

use crate::hal::fs::Cells;

pub struct Ring {
    pub head: u64,
    pub used: u64,
}

//@ #[total]
pub fn empty() -> Ring
//@ ensures ready { result.head ≡ 0 × result.used ≡ 0 }
{
    Ring { head: 0, used: 0 }
}

//@ #[total]
pub fn push<C: Cells>(ring: &mut Ring, cells: &mut C, byte: u8)
//@ requires space { ring.old.head < 32 × ring.old.used < 32 }
//@ ensures advance { ring.new.head ≡ ring.old.head × ring.new.used ≡ ring.old.used + 1 }
//@ ensures append { specs.pipe.at (C-Cells.array cells.new) ring.new.head ring.old.used ≡ byte }
//@ ensures prefix { (i : ℕ) → i < ring.old.used → specs.pipe.at (C-Cells.array cells.new) ring.new.head i ≡ specs.pipe.at (C-Cells.array cells.old) ring.old.head i }
{
    let tail = (ring.head + ring.used) % 32;
    cells.set(tail, byte);
    ring.used += 1;
}

//@ #[total]
pub fn pop<C: Cells>(ring: &mut Ring, cells: &C) -> u8
//@ requires nonempty { ring.old.head < 32 × 0 < ring.old.used × ring.old.used ≤ 32 }
//@ ensures advance { ring.new.head ≡ (ring.old.head + 1) % 32 × ring.new.used + 1 ≡ ring.old.used }
//@ ensures front { result ≡ specs.pipe.at (C-Cells.array cells.now) ring.old.head 0 }
//@ ensures suffix { (i : ℕ) → i < ring.new.used → specs.pipe.at (C-Cells.array cells.now) ring.new.head i ≡ specs.pipe.at (C-Cells.array cells.now) ring.old.head (i + 1) }
{
    let byte = cells.get(ring.head);
    ring.head = (ring.head + 1) % 32;
    ring.used -= 1;
    byte
}

pub const DONE: u8 = 0;
pub const WAIT: u8 = 1;
pub const MOVE: u8 = 2;

/// As in the chapter, check availability before the zero-length case.
//@ #[total]
pub fn choice(writing: bool, used: u64, alive: bool, left: u64) -> u8
//@ requires capacity { used ≤ 32 }
//@ ensures selected { result ≡ specs.pipe.choice writing used alive left }
//@ ensures progress { result ≡ 2 → 0 < left × (writing ≡ true → used < 32) × (writing ≡ false → 0 < used) }
{
    if writing && used == 32 {
        return WAIT;
    }
    if !writing && used == 0 {
        return if alive { WAIT } else { DONE };
    }
    if left == 0 {
        DONE
    } else {
        MOVE
    }
}
