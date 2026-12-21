//@ #![dialect(Rust)]
//! ECALL routing, checked image names, console input and status writeback.
use crate::hal::walk::{PhysMem, UserBytes};
use crate::kernel::mm::walk;

pub const WRITE: u8 = 1;
pub const EXIT: u8 = 2;
pub const YIELD: u8 = 3;
pub const GET_TIME: u8 = 4;
pub const SBRK: u8 = 5;
pub const MUNMAP: u8 = 6;
pub const MMAP: u8 = 7;
pub const READ: u8 = 8;
pub const SET_PRIORITY: u8 = 9;
pub const GETPID: u8 = 10;
pub const FORK: u8 = 11;
pub const EXEC: u8 = 12;
pub const WAITPID: u8 = 13;
pub const SPAWN: u8 = 14;

//@ #[total]
pub fn operation(id: u64) -> u8
//@ ensures selected { result ≡ specs.syscall.operation id }
{
    match id {
        64 => WRITE,
        93 => EXIT,
        124 => YIELD,
        169 => GET_TIME,
        214 => SBRK,
        215 => MUNMAP,
        222 => MMAP,
        63 => READ,
        140 => SET_PRIORITY,
        172 => GETPID,
        220 => FORK,
        221 => EXEC,
        260 => WAITPID,
        400 => SPAWN,
        _ => 0,
    }
}

/// Read at most the candidate's length, including its NUL. The catalog
/// bounds the loop even for a completely unterminated user string.
//@ #[total]
pub fn matches<P: PhysMem, N: crate::hal::catalog::Name>(
    mem: &P,
    name: &N,
    root: u64,
    start: u64,
) -> bool
//@ ensures exact {
//@     (result ≡ true) ↔ (start + N-Name.size name.now < 2 ^ 64 ×
//@        specs.syscall.Prefix (P-PhysMem.words mem.now) (N-Name.ram name.now) (N-Name.file name.now)
//@        root start (N-Name.size name.now))
//@ }
{
    let len = name.length();
    if start > 0xffff_ffff_ffff_ffff - len {
        return false;
    }
    let mut i = 0u64;
    while i < len {
        let pa = walk::translate_user(mem, root, start + i, 2);
        if !pa.0 || name.load(pa.1) != name.expected(i) {
            return false;
        }
        i += 1;
    }
    true
}

/// A single SBI receive event. Retry in a new kernel continuation when
/// the console has no input. The polling loop need not terminate.
//@ #[total]
pub fn input<P: PhysMem, B: UserBytes, I: crate::hal::Input>(
    mem: &P,
    bytes: &mut B,
    root: u64,
    va: u64,
    source: &mut I,
) -> u64
//@ ensures denied {
//@     (specs.walk.translate (P-PhysMem.words mem.now) root va 4).0 ≡ false →
//@       result ≡ 0xffff_ffff_ffff_ffff × bytes.new ≡ bytes.old × source.new ≡ source.old
//@ }
//@ ensures polled {
//@     (specs.walk.translate (P-PhysMem.words mem.now) root va 4).0 ≡ true →
//@       I-Input.event source.new ≡ 0xffff_ffff_ffff_ffff
//@ }
//@ ensures idle {
//@     (specs.walk.translate (P-PhysMem.words mem.now) root va 4).0 ≡ true →
//@       I-Input.event source.old ≡ 0xffff_ffff_ffff_ffff → result ≡ 0 × bytes.new ≡ bytes.old
//@ }
//@ ensures fixed { B-UserBytes.watch bytes.new ≡ B-UserBytes.watch bytes.old }
//@ ensures stored {
//@     (specs.walk.translate (P-PhysMem.words mem.now) root va 4).0 ≡ true →
//@       I-Input.event source.old < 0xffff_ffff_ffff_ffff → result ≡ 1 ×
//@       B-UserBytes.byte bytes.new ≡ specs.walk.byte_effect
//@         (specs.walk.translate (P-PhysMem.words mem.now) root va 4) true (I-Input.event source.old)
//@         (B-UserBytes.watch bytes.old) (B-UserBytes.byte bytes.old)
//@ }
{
    if !walk::translate_user(mem, root, va, 4).0 {
        return 0xffff_ffff_ffff_ffff;
    }
    let event = source.poll();
    if event == 0xffff_ffff_ffff_ffff {
        return 0;
    }
    walk::access_byte(mem, bytes, root, true, va, event);
    1
}

/// Write exactly four bytes of an i32, even across nonadjacent frames.
//@ #[total]
pub fn write_exit<P: PhysMem, B: UserBytes>(
    mem: &P,
    bytes: &mut B,
    root: u64,
    va: u64,
    code: u32,
) -> bool
//@ ensures fixed { B-UserBytes.watch bytes.new ≡ B-UserBytes.watch bytes.old }
//@ ensures ok { result ≡ (specs.walk.plan (P-PhysMem.words mem.now) root va 4).0 }
//@ ensures rejected { result ≡ false → bytes.new ≡ bytes.old }
//@ ensures effect {
//@     B-UserBytes.byte bytes.new ≡ specs.syscall.status_byte
//@     (specs.walk.plan (P-PhysMem.words mem.now) root va 4) code
//@     (B-UserBytes.watch bytes.old) (B-UserBytes.byte bytes.old)
//@ }
{
    let p = walk::write_plan(mem, root, va, 4);
    if !p.0 {
        return false;
    }
    bytes.copy_le(p.1, 0, p.2, code as u64, 0);
    if p.2 < 4 {
        bytes.copy_le(p.3, p.2, 4 - p.2, code as u64, 0);
    }
    true
}
