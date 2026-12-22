//@ #![dialect(Rust)]
//! The occupied length distinguishes a full ring from an empty one when
//! the tail wraps to the head. Each successful step moves one byte.

use crate::hal::fs::{Cells, Table};
use crate::hal::walk::{PhysMem, UserBytes};
use crate::kernel::{fs::fd, mm::walk, record};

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

/// Check the complete output range, publish both ends in order and then
/// write both descriptors. The page table is stable throughout the call.
//@ #[total]
pub fn create<P: PhysMem, B: UserBytes, T: Table>(
    mem: &P,
    bytes: &mut B,
    root: u64,
    va: u64,
    table: &mut T,
) -> (bool, u64, u64)
//@ requires room { T-Table.count table.old < 0xffff_ffff_ffff_fffe }
//@ requires endpoints { 0 < T-Table.pending table.old × 0 < T-Table.queued table.old × T-Table.pending table.old ≢ T-Table.queued table.old }
//@ ensures accepted { result.0 ≡ (specs.walk.plan (P-PhysMem.words mem.now) root va 16).0 }
//@ ensures denied { result.0 ≡ false → table.new ≡ table.old × bytes.new ≡ bytes.old }
//@ ensures ordered { result.0 ≡ true → result.1 < result.2 × result.2 < T-Table.count table.new }
//@ ensures bounds { result.0 ≡ true → result.1 ≤ T-Table.count table.old × result.2 ≤ T-Table.count table.old + 1 }
//@ ensures free {
//@     result.0 ≡ true → (result.1 < T-Table.count table.old → T-Table.slots table.old result.1 ≡ 0)
//@       × (result.2 < T-Table.count table.old → T-Table.slots table.old result.2 ≡ 0)
//@ }
//@ ensures minimal { result.0 ≡ true → (i : ℕ) → i < result.2 → i ≢ result.1 → T-Table.slots table.old i ≢ 0 }
//@ ensures installed {
//@     result.0 ≡ true → T-Table.slots table.new result.1 ≡ T-Table.pending table.old
//@       × T-Table.slots table.new result.2 ≡ T-Table.queued table.old
//@ }
//@ ensures rest { result.0 ≡ true → (i : ℕ) → i < T-Table.count table.old → i ≢ result.1 → i ≢ result.2 → T-Table.slots table.new i ≡ T-Table.slots table.old i }
//@ ensures effect {
//@     B-UserBytes.byte bytes.new ≡ specs.walk.store_pair (specs.walk.plan (P-PhysMem.words mem.now) root va 16)
//@         result.1 result.2 (B-UserBytes.watch bytes.old) (B-UserBytes.byte bytes.old)
//@ }
{
    if !walk::write_plan(mem, root, va, 16).0 {
        return (false, 0, 0);
    }
    let read = fd::publish(table);
    let write = fd::publish(table);
    let ok = record::store(mem, bytes, root, va, read, write);
    (ok, read, write)
}

pub const FAULT: u8 = 3;

/// Execute one byte of a preflighted request. A blocked continuation
/// keeps only its progress, no user pointers or ring borrow.
//@ #[total]
pub fn step<P: PhysMem, B: UserBytes, C: Cells>(
    mem: &P,
    bytes: &mut B,
    root: u64,
    va: u64,
    len: u64,
    done: u64,
    writing: bool,
    alive: bool,
    ring: &mut Ring,
    cells: &mut C,
) -> (u8, u64)
//@ requires bounds { ring.old.used ≤ 32 × ring.old.head < 32 × done ≤ len × va + len < 2 ^ 64 }
//@ ensures stable { ring.new.used ≤ 32 × ring.new.head < 32 × result.1 ≤ len }
//@ ensures selection {
//@     result.0 ≡ specs.pipe.decision writing ring.old.used alive (len - done)
//@         (specs.walk.translate (P-PhysMem.words mem.now) root (va + done) (specs.syscall.permission writing)).0
//@ }
//@ ensures pause { result.0 ≢ 2 → result.1 ≡ done × ring.new ≡ ring.old × cells.new ≡ cells.old × bytes.new ≡ bytes.old }
//@ ensures advance { result.0 ≡ 2 → result.1 ≡ done + 1 }
//@ ensures enqueue {
//@     result.0 ≡ 2 → writing ≡ true →
//@       ring.new.used ≡ ring.old.used + 1 × bytes.new ≡ bytes.old
//@       × specs.pipe.at (C-Cells.array cells.new) ring.new.head ring.old.used
//@             ≡ cond (eqb (specs.walk.translate (P-PhysMem.words mem.now) root (va + done) 2).1 (B-UserBytes.watch bytes.old)) (B-UserBytes.byte bytes.old) (B-UserBytes.other bytes.old)
//@       × ((i : ℕ) → i < ring.old.used → specs.pipe.at (C-Cells.array cells.new) ring.new.head i ≡ specs.pipe.at (C-Cells.array cells.old) ring.old.head i)
//@ }
//@ ensures dequeue {
//@     result.0 ≡ 2 → writing ≡ false →
//@       ring.new.used + 1 ≡ ring.old.used × B-UserBytes.watch bytes.new ≡ B-UserBytes.watch bytes.old
//@       × B-UserBytes.byte bytes.new ≡ cond (eqb (specs.walk.translate (P-PhysMem.words mem.now) root (va + done) 4).1 (B-UserBytes.watch bytes.old))
//@             (specs.pipe.at (C-Cells.array cells.old) ring.old.head 0) (B-UserBytes.byte bytes.old)
//@       × ((i : ℕ) → i < ring.new.used → specs.pipe.at (C-Cells.array cells.new) ring.new.head i ≡ specs.pipe.at (C-Cells.array cells.old) ring.old.head (i + 1))
//@ }
{
    let action = choice(writing, ring.used, alive, len - done);
    if action != MOVE {
        return (action, done);
    }
    let need = if writing { 2u8 } else { 4u8 };
    let pa = walk::translate_user(mem, root, va + done, need);
    if !pa.0 {
        return (FAULT, done);
    }
    if writing {
        push(ring, cells, bytes.read_user_byte(pa.1));
    } else {
        bytes.write_user_byte(pa.1, pop(ring, cells));
    }
    (MOVE, done + 1)
}

/// Check the endpoint direction and every user page before changing
/// either the ring or the destination of a potentially blocking transfer.
//@ #[total]
pub fn admit<P: PhysMem>(
    mem: &P,
    root: u64,
    va: u64,
    len: u64,
    writer: bool,
    writing: bool,
) -> bool
//@ ensures grant {
//@     (result ≡ true) ↔ (writer ≡ writing × va + len < 2 ^ 64
//@       × specs.walk.Accessible (specs.syscall.permission writing) (P-PhysMem.words mem.now) root va (va + len))
//@ }
{
    let need = if writing { 2u8 } else { 4u8 };
    writer == writing && walk::accessible(mem, root, va, len, need)
}
