//@ #![dialect(Rust)]
//! Shared legacy VirtIO queue policy. Only one chain is in flight.
use crate::hal::block::Queue;

pub const MMIO: u64 = 0x1000_1000;

/// The arena is wholly inside identity-mapped kernel RAM.
//@ #[total]
pub fn valid_arena(base: u64) -> bool
//@ ensures layout { (result ≡ true) ↔ specs.device.Arena base }
{
    base >= 0x8020_0000 && base <= 0x8800_0000 - 12288 && base % 4096 == 0
}

/// Header, status and payload start in the third DMA page.
//@ #[total]
pub fn buffers(base: u64) -> (u64, u64, u64)
//@ requires pinned { specs.device.Arena base }
//@ ensures exact { result ≡ (base + 8192, base + 8208, base + 8704) }
//@ ensures disjoint { result.0 + 16 ≤ result.1 × result.1 < result.2 × result.2 + 512 ≤ base + 12288 }
{
    (base + 8192, base + 8208, base + 8704)
}

/// A rolling 16-bit index and its current slot in the 16-entry ring.
//@ #[total]
pub fn advance(cursor: u16) -> (u16, u16)
//@ ensures slot { result.0 ≡ cursor % 16 × result.0 < 16 }
//@ ensures next { result.1 ≡ (cursor + 1) % 65536 }
{
    let next = if cursor == 65535 { 0 } else { cursor + 1 };
    (cursor % 16, next)
}

/// A delayed or unrelated completion must not release the buffer.
//@ #[total]
pub fn completed(cursor: u16, used: u16, head: u32, status: u8) -> bool
//@ ensures chain { (result ≡ true) ↔ (used ≡ (cursor + 1) % 65536 × head ≡ 0 × status ≡ 0) }
{
    used == advance(cursor).1 && head == 0 && status == 0
}

/// Copy one block between the caller and disk. The watched sector and
/// watched byte offset are arbitrary and fixed across the transaction.
//@ #[total]
pub fn transfer<Q: Queue>(port: &mut Q, sector: u64, len: u64, writing: bool) -> bool
//@ ensures accepted { (result ≡ true) ↔ specs.device.Allowed (Q-Queue.sample port.old) sector len }
//@ ensures rejected { result ≡ false → port.new ≡ port.old }
//@ ensures idle { result ≡ true → (Q-Queue.sample port.new).stage ≡ 0 }
//@ ensures stable { result ≡ true → (Q-Queue.sample port.new).capacity ≡ (Q-Queue.sample port.old).capacity × (Q-Queue.sample port.new).watch ≡ (Q-Queue.sample port.old).watch }
//@ ensures read { result ≡ true → writing ≡ false → sector ≡ (Q-Queue.sample port.old).watch → (Q-Queue.sample port.new).host ≡ (Q-Queue.sample port.old).disk }
//@ ensures input { result ≡ true → writing ≡ true → (Q-Queue.sample port.new).host ≡ (Q-Queue.sample port.old).host }
//@ ensures write { (Q-Queue.sample port.new).disk ≡ cond (result && writing && eqb (Q-Queue.sample port.old).watch sector) (Q-Queue.sample port.old).host (Q-Queue.sample port.old).disk }
{
    let (count, idle) = port.inspect();
    if !idle || sector >= count || len != 512 {
        return false;
    }
    let flags = if writing { 1 } else { 3 };
    port.submit(sector, writing, flags);
    port.wait();
    port.consume();
    true
}

/// A/D may vary, but the full low V/R/W/X/U bits must be supervisor RW.
//@ #[total]
pub fn direct(pte: u64, page: u64) -> bool
//@ ensures mapped { (result ≡ true) ↔ (pte < 2 ^ 54 × bit_and pte 31 ≡ 7 × specs.walk.ppn pte ≡ page) }
{
    pte < 0x40_0000_0000_0000 && pte & 31 == 7 && crate::kernel::mm::walk::ppn(pte) == page
}

/// Decode one descriptor of the only chain. The status byte terminates it.
//@ #[total]
pub fn descriptor(base: u64, index: u8, flags: u16) -> (u64, u32, u16, u16)
//@ requires pinned { specs.device.Arena base }
//@ requires slot { index < 3 }
//@ requires direction { flags ≡ 1 ⊎ flags ≡ 3 }
//@ ensures header { index ≡ 0 → result ≡ (base + 8192, 16, 1, 1) }
//@ ensures payload { index ≡ 1 → result ≡ (base + 8704, 512, flags, 2) }
//@ ensures status { index ≡ 2 → result ≡ (base + 8208, 1, 2, 0) }
//@ ensures footprint { base + 8192 ≤ result.0 × result.0 + result.1 ≤ base + 12288 }
{
    let (header, status, payload) = buffers(base);
    if index == 0 {
        (header, 16, 1, 1)
    } else if index == 1 {
        (payload, 512, flags, 2)
    } else {
        (status, 1, 2, 0)
    }
}
