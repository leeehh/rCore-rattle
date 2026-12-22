//@ #![dialect(Rust)]
//! A file offset belongs to an open description, not an FD or a path.
use crate::hal::walk::{Output, PhysMem};
use crate::kernel::mm::walk;

/// Derive the exact length from the stable file size before touching memory.
/// An independent open can truncate the file below this handle's offset.
//@ #[total]
pub fn extent(writing: bool, size: u64, offset: u64, len: u64) -> u64
//@ ensures exact { result ≡ specs.syscall.extent writing size offset len }
//@ ensures short { result ≤ len }
//@ ensures eof { writing ≡ false → size ≤ offset → result ≡ 0 }
{
    if writing {
        len
    } else if size <= offset {
        0
    } else if size - offset < len {
        size - offset
    } else {
        len
    }
}

//@ #[total]
pub fn allowed(writing: bool, readable: bool, writable: bool, offset: u64, len: u64) -> bool
//@ ensures exact { result ≡ specs.syscall.allowed writing readable writable offset len }
{
    if writing {
        writable && offset <= 8_468_480 && len <= 8_468_480 - offset
    } else {
        readable
    }
}

/// The exclusive inode borrow stabilizes its length and byte contents.
/// The port transfers each page-local piece using the granted direction.
//@ #[total]
pub fn transfer<P: PhysMem, O: Output>(
    mem: &P,
    out: &mut O,
    root: u64,
    va: u64,
    len: u64,
    writing: bool,
    size: u64,
    offset: u64,
) -> (bool, u64)
//@ requires fresh { O-Output.count out.old ≡ 0 }
//@ ensures granted {
//@     (result.0 ≡ true) ↔ (va + len < 2 ^ 64 × specs.walk.Accessible (specs.syscall.permission writing) (P-PhysMem.words mem.now) root va (va + len))
//@ }
//@ ensures short { result.1 ≤ len × O-Output.count out.new ≡ result.1 }
//@ ensures rejected { result.0 ≡ false → out.new ≡ out.old × result.1 ≡ 0 }
//@ ensures effect { result.0 ≡ true → result.1 ≡ specs.syscall.extent writing size offset len }
//@ ensures fixed { O-Output.watch out.new ≡ O-Output.watch out.old }
//@ ensures physical {
//@     O-Output.watch out.old < result.1 →
//@     specs.walk.translate (P-PhysMem.words mem.now) root (va + O-Output.watch out.old) (specs.syscall.permission writing)
//@       ≡ (true, O-Output.source out.new)
//@ }
{
    let need = if writing { 2u8 } else { 4u8 };
    if !walk::accessible(mem, root, va, len, need) {
        return (false, 0);
    }
    let count = extent(writing, size, offset, len);
    let mut cursor = va;
    let end = va + count;
    while cursor < end {
        let pa = walk::translate_user(mem, root, cursor, need);
        if !pa.0 {
            return (false, 0);
        }
        let n = walk::span(cursor, end - cursor);
        out.fragment(pa.1, n);
        cursor += n;
    }
    (true, count)
}

//@ #[total]
pub fn advance(offset: u64, got: u64) -> u64
//@ requires space { offset + got < 2 ^ 64 }
//@ ensures exact { result ≡ offset + got }
{
    offset + got
}
