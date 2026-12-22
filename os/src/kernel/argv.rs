//@ #![dialect(Rust)]
//! Read arguments through the old page table and build the private user stack.
//! All stack offsets are relative to the bottom of the new two-page stack.
use crate::hal::argv::{Source, Stack};
use crate::hal::walk::PhysMem;
use crate::kernel::mm::walk;

/// Read one byte of an unaligned RV64 word split across two frames.
//@ #[total]
fn octet<B: Source>(bytes: &B, first: u64, n: u64, second: u64, i: u64) -> u64
//@ requires range { i < 8 × first % 4096 + n ≤ 4096 × second % 4096 ≡ 0 }
//@ requires physical { first < 2 ^ 56 × second < 2 ^ 56 }
//@ ensures fits { result < 256 }
//@ ensures loaded {
//@     result ≡ specs.argv.octet first n second i (B-Source.ram bytes.now)
//@ }
{
    let pa = if i < n { first + i } else { second + (i - n) };
    bytes.load(pa) as u64
}

/// Decode four consecutive little-endian bytes.
//@ #[total]
fn half<B: Source>(bytes: &B, first: u64, n: u64, second: u64, i: u64) -> u64
//@ requires range { i ≤ 4 × first % 4096 + n ≤ 4096 × second % 4096 ≡ 0 }
//@ requires physical { first < 2 ^ 56 × second < 2 ^ 56 }
//@ ensures fits { result < 4294967296 }
//@ ensures little {
//@     result ≡ specs.argv.half first n second i (B-Source.ram bytes.now)
//@ }
{
    let a = octet(bytes, first, n, second, i);
    let b = octet(bytes, first, n, second, i + 1);
    let c = octet(bytes, first, n, second, i + 2);
    let d = octet(bytes, first, n, second, i + 3);
    a + b * 256 + c * 65536 + d * 16777216
}

/// Both parts must have U/R permission before any load. The second
/// address is ignored for words contained in the first page.
//@ #[total]
pub fn word<P: PhysMem, B: Source>(mem: &P, bytes: &B, root: u64, addr: u64) -> (bool, u64)
//@ ensures accepted {
//@     (result.0 ≡ true) ↔ (addr + 8 < 2 ^ 64 × specs.walk.Readable (P-PhysMem.words mem.now) root addr (addr + 8))
//@ }
//@ ensures little {
//@     result.0 ≡ true → result.1 ≡ specs.argv.word (P-PhysMem.words mem.now) root addr
//@         (B-Source.ram bytes.now)
//@ }
{
    if addr > 0xffff_ffff_ffff_ffff - 8 {
        return (false, 0);
    }
    let first = walk::translate_user(mem, root, addr, 2);
    if !first.0 {
        return (false, 0);
    }
    let n = walk::span(addr, 8);
    let mut second = 0u64;
    if n < 8 {
        let next = walk::translate_user(mem, root, addr + n, 2);
        if !next.0 {
            return (false, 0);
        }
        second = next.1;
    }
    let lo = half(bytes, first.1, n, second, 0);
    let hi = half(bytes, first.1, n, second, 4);
    (true, lo + hi * 4294967296)
}

/// At most 1023 argument pointers and one terminating null can fit.
/// 1024 denotes failure. No string wrapping or file-name limit is used.
//@ #[total]
fn count<P: PhysMem, B: Source>(mem: &P, bytes: &B, root: u64, vector: u64) -> u64
//@ ensures bounded { result ≤ 1024 }
//@ ensures valid { result < 1024 → 0 < vector × vector + result * 8 + 8 < 2 ^ 64 }
//@ ensures first {
//@     result < 1024 → specs.argv.Vector (P-PhysMem.words mem.now) root vector result (B-Source.ram bytes.now)
//@ }
//@ ensures null {
//@     result < 1024 → specs.walk.Readable (P-PhysMem.words mem.now) root (vector + result * 8) (vector + result * 8 + 8)
//@         × specs.argv.word (P-PhysMem.words mem.now) root (vector + result * 8)
//@         (B-Source.ram bytes.now) ≡ 0
//@ }
{
    if vector == 0 {
        return 1024;
    }
    let mut i = 0u64;
    while i < 1024 {
        if vector > 0xffff_ffff_ffff_ffff - i * 8 {
            return 1024;
        }
        let slot = word(mem, bytes, root, vector + i * 8);
        if !slot.0 {
            return 1024;
        }
        if slot.1 == 0 {
            return i;
        }
        i += 1;
    }
    1024
}

/// Include the terminating NUL. Zero indicates inaccessible or unterminated.
//@ #[total]
fn length<P: PhysMem, B: Source>(mem: &P, bytes: &B, root: u64, src: u64, limit: u64) -> u64
//@ requires bounded { limit ≤ 8192 }
//@ ensures fits { result ≤ limit }
//@ ensures valid { 0 < result → src + result ≤ 2 ^ 64 }
//@ ensures text {
//@     0 < result → specs.argv.Text (P-PhysMem.words mem.now) root src (result - 1) (B-Source.ram bytes.now)
//@ }
//@ ensures nul {
//@     0 < result → specs.argv.source (P-PhysMem.words mem.now) root (src + result - 1)
//@         (B-Source.ram bytes.now) ≡ (true, 0)
//@ }
{
    let mut i = 0u64;
    while i < limit {
        if src > 0xffff_ffff_ffff_ffff - i {
            return 0;
        }
        let pa = walk::translate_user(mem, root, src + i, 2);
        if !pa.0 {
            return 0;
        }
        if bytes.load(pa.1) == 0 {
            return i + 1;
        }
        i += 1;
    }
    0
}

/// A pointwise contract covers every byte, even across non-adjacent frames.
//@ #[total]
fn copy<P: PhysMem, B: Source, S: Stack>(
    mem: &P,
    bytes: &B,
    stack: &mut S,
    root: u64,
    src: u64,
    dst: u64,
    size: u64,
) -> bool
//@ requires readable_range { src + size ≤ 2 ^ 64 }
//@ requires room { dst + size ≤ 8192 }
//@ ensures fixed { S-Stack.watch stack.new ≡ S-Stack.watch stack.old }
//@ ensures history { S-Stack.pointer_value stack.new ≡ S-Stack.pointer_value stack.old }
//@ ensures stored {
//@     result ≡ true → specs.argv.Copied (P-PhysMem.words mem.now) root src dst size
//@         (B-Source.ram bytes.now)
//@         (S-Stack.watch stack.old) (S-Stack.byte stack.old) (S-Stack.byte stack.new)
//@ }
{
    let mut i = 0u64;
    while i < size {
        let pa = walk::translate_user(mem, root, src + i, 2);
        if !pa.0 {
            return false;
        }
        stack.put(dst + i, bytes.load(pa.1));
        i += 1;
    }
    true
}

/// Build argv in an unpublished image. The source tree must stay live and
/// unchanged for both passes. Failure discards the entire staged image.
//@ #[total]
pub fn pack<P: PhysMem, B: Source, S: Stack>(
    mem: &P,
    bytes: &B,
    stack: &mut S,
    root: u64,
    vector: u64,
    top: u64,
) -> (bool, u64, u64, u64)
//@ ensures layout { result.0 ≡ true → specs.argv.Layout top result.1 result.2 result.3 }
//@ ensures original {
//@     result.0 ≡ true → 0 < vector × vector + result.1 * 8 + 8 < 2 ^ 64
//@       × specs.argv.Vector (P-PhysMem.words mem.now) root vector result.1 (B-Source.ram bytes.now)
//@       × specs.walk.Readable (P-PhysMem.words mem.now) root (vector + result.1 * 8) (vector + result.1 * 8 + 8)
//@       × specs.argv.word (P-PhysMem.words mem.now) root (vector + result.1 * 8) (B-Source.ram bytes.now) ≡ 0
//@ }
//@ ensures pointers {
//@     result.0 ≡ true → specs.argv.Slots (top - 8192) (result.2 - (top - 8192)) result.1
//@         (result.3 - (top - 8192)) (S-Stack.watch stack.old) (S-Stack.pointer_value stack.new)
//@ }
//@ ensures fixed { S-Stack.watch stack.new ≡ S-Stack.watch stack.old }
//@ ensures null { result.0 ≡ true → 8184 ≤ S-Stack.watch stack.old → S-Stack.watch stack.old < 8192 → S-Stack.byte stack.new ≡ 0 }
//@ ensures below { result.0 ≡ true → S-Stack.watch stack.old + top - 8192 < result.3 → S-Stack.byte stack.new ≡ S-Stack.byte stack.old }
{
    if top < 8192 || top % 4096 != 0 {
        return (false, 0, 0, 0);
    }
    let argc = count(mem, bytes, root, vector);
    if argc == 1024 {
        return (false, 0, 0, 0);
    }
    let bottom = top - 8192;
    let table = 8184 - argc * 8;
    let mut cursor = table;
    let mut i = 0u64;
    while i < argc {
        let slot = word(mem, bytes, root, vector + i * 8);
        if !slot.0 || slot.1 == 0 {
            return (false, 0, 0, 0);
        }
        let size = length(mem, bytes, root, slot.1, cursor);
        if size == 0 {
            return (false, 0, 0, 0);
        }
        cursor -= size;
        if !copy(mem, bytes, stack, root, slot.1, cursor, size) {
            return (false, 0, 0, 0);
        }
        stack.pointer(table + i * 8, bottom + cursor);
        i += 1;
    }
    stack.pointer(8184, 0);
    (true, argc, bottom + table, bottom + (cursor - cursor % 8))
}
