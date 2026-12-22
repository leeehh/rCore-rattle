//@ #![dialect(Rust)]
//! ECALL routing, checked image names, console input and status writeback.
use crate::hal::walk::{PhysMem, UserBytes};
use crate::kernel::mm::walk;

pub const DUP: u8 = 1;
pub const UNLINK: u8 = 2;
pub const LINK: u8 = 3;
pub const OPEN: u8 = 4;
pub const CLOSE: u8 = 5;
pub const PIPE: u8 = 6;
pub const READ: u8 = 7;
pub const WRITE: u8 = 8;
pub const FSTAT: u8 = 9;
pub const EXIT: u8 = 10;
pub const SLEEP: u8 = 11;
pub const YIELD: u8 = 12;
pub const KILL: u8 = 13;
pub const SET_PRIORITY: u8 = 14;
pub const GET_TIME: u8 = 15;
pub const GETPID: u8 = 16;
pub const GETTID: u8 = 17;
pub const MUNMAP: u8 = 18;
pub const FORK: u8 = 19;
pub const EXEC: u8 = 20;
pub const MMAP: u8 = 21;
pub const WAITPID: u8 = 22;
pub const SPAWN: u8 = 23;
pub const THREAD_CREATE: u8 = 24;
pub const WAITTID: u8 = 25;
pub const MUTEX_CREATE: u8 = 26;
pub const MUTEX_LOCK: u8 = 27;
pub const MUTEX_UNLOCK: u8 = 28;
pub const SEMAPHORE_CREATE: u8 = 29;
pub const SEMAPHORE_UP: u8 = 30;
pub const ENABLE_DEADLOCK_DETECT: u8 = 31;
pub const SEMAPHORE_DOWN: u8 = 32;
pub const CONDVAR_CREATE: u8 = 33;
pub const CONDVAR_SIGNAL: u8 = 34;
pub const CONDVAR_WAIT: u8 = 35;

//@ #[total]
pub fn operation(id: u64) -> u8
//@ ensures selected { result ≡ specs.syscall.operation id }
{
    match id {
        24 => DUP,
        35 => UNLINK,
        37 => LINK,
        56 => OPEN,
        57 => CLOSE,
        59 => PIPE,
        63 => READ,
        64 => WRITE,
        80 => FSTAT,
        93 => EXIT,
        101 => SLEEP,
        124 => YIELD,
        129 => KILL,
        140 => SET_PRIORITY,
        169 => GET_TIME,
        172 => GETPID,
        178 => GETTID,
        215 => MUNMAP,
        220 => FORK,
        221 => EXEC,
        222 => MMAP,
        260 => WAITPID,
        400 => SPAWN,
        460 => THREAD_CREATE,
        462 => WAITTID,
        463 => MUTEX_CREATE,
        464 => MUTEX_LOCK,
        466 => MUTEX_UNLOCK,
        467 => SEMAPHORE_CREATE,
        468 => SEMAPHORE_UP,
        469 => ENABLE_DEADLOCK_DETECT,
        470 => SEMAPHORE_DOWN,
        471 => CONDVAR_CREATE,
        472 => CONDVAR_SIGNAL,
        473 => CONDVAR_WAIT,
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

/// Translate only synchronous fault classes. Timers and ECALLs never queue
/// a fault and do not use their low scause bits as a signal number.
//@ #[total]
pub fn fault_number(action: u8) -> u64
//@ ensures signal { result ≡ cond (eqb action 2) 11 (cond (eqb action 3) 4 0) }
{
    match action {
        crate::kernel::trap::FAULT => 11,
        crate::kernel::trap::ILLEGAL => 4,
        _ => 0,
    }
}
