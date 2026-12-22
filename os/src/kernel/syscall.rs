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
pub const OPEN: u8 = 15;
pub const CLOSE: u8 = 16;
pub const LINK: u8 = 17;
pub const UNLINK: u8 = 18;
pub const FSTAT: u8 = 19;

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
        56 => OPEN,
        57 => CLOSE,
        37 => LINK,
        35 => UNLINK,
        80 => FSTAT,
        _ => 0,
    }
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
