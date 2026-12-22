//@ #![dialect(Rust)]
//! Decode the RV64 user call number. Tag zero retains the unsupported-call panic.

pub const DUP: u8 = 1;
pub const CONNECT: u8 = 2;
pub const LISTEN: u8 = 3;
pub const ACCEPT: u8 = 4;
pub const OPEN: u8 = 5;
pub const CLOSE: u8 = 6;
pub const PIPE: u8 = 7;
pub const READ: u8 = 8;
pub const WRITE: u8 = 9;
pub const EXIT: u8 = 10;
pub const SLEEP: u8 = 11;
pub const YIELD: u8 = 12;
pub const KILL: u8 = 13;
pub const GET_TIME: u8 = 14;
pub const GETPID: u8 = 15;
pub const FORK: u8 = 16;
pub const EXEC: u8 = 17;
pub const WAITPID: u8 = 18;
pub const THREAD_CREATE: u8 = 19;
pub const GETTID: u8 = 20;
pub const WAITTID: u8 = 21;
pub const MUTEX_CREATE: u8 = 22;
pub const MUTEX_LOCK: u8 = 23;
pub const MUTEX_UNLOCK: u8 = 24;
pub const SEMAPHORE_CREATE: u8 = 25;
pub const SEMAPHORE_UP: u8 = 26;
pub const SEMAPHORE_DOWN: u8 = 27;
pub const CONDVAR_CREATE: u8 = 28;
pub const CONDVAR_SIGNAL: u8 = 29;
pub const CONDVAR_WAIT: u8 = 30;
pub const FRAMEBUFFER: u8 = 31;
pub const FRAMEBUFFER_FLUSH: u8 = 32;
pub const EVENT_GET: u8 = 33;
pub const KEY_PRESSED: u8 = 34;

//@ #[total]
pub fn operation(id: u64) -> u8
//@ ensures selected { result ≡ specs.syscall.operation id }
{
    match id {
        24 => DUP,
        29 => CONNECT,
        30 => LISTEN,
        31 => ACCEPT,
        56 => OPEN,
        57 => CLOSE,
        59 => PIPE,
        63 => READ,
        64 => WRITE,
        93 => EXIT,
        101 => SLEEP,
        124 => YIELD,
        129 => KILL,
        169 => GET_TIME,
        172 => GETPID,
        220 => FORK,
        221 => EXEC,
        260 => WAITPID,
        1000 => THREAD_CREATE,
        1001 => GETTID,
        1002 => WAITTID,
        1010 => MUTEX_CREATE,
        1011 => MUTEX_LOCK,
        1012 => MUTEX_UNLOCK,
        1020 => SEMAPHORE_CREATE,
        1021 => SEMAPHORE_UP,
        1022 => SEMAPHORE_DOWN,
        1030 => CONDVAR_CREATE,
        1031 => CONDVAR_SIGNAL,
        1032 => CONDVAR_WAIT,
        2000 => FRAMEBUFFER,
        2001 => FRAMEBUFFER_FLUSH,
        3000 => EVENT_GET,
        3001 => KEY_PRESSED,
        _ => 0,
    }
}

/// Read the ABI slots and advance the trapping frame before re-enabling SIE.
/// The return value is written to the active frame, which exec can replace.
//@ #[total]
pub fn prepare<F: crate::hal::trap::UserFrame>(frame: &mut F) -> (usize, [usize; 3])
//@ requires room { F-UserFrame.pc frame.old + 4 < 2 ^ 64 }
//@ ensures pc { F-UserFrame.pc frame.new ≡ F-UserFrame.pc frame.old + 4 }
//@ ensures stable { F-UserFrame.reg frame.new ≡ F-UserFrame.reg frame.old }
//@ ensures call { result.0 ≡ F-UserFrame.reg frame.old 17 }
//@ ensures args {
//@     result.1 ≡ F-UserFrame.reg frame.old 10 ∷ F-UserFrame.reg frame.old 11 ∷
//@         F-UserFrame.reg frame.old 12 ∷ []
//@ }
{
    let next = crate::kernel::trap::resume_pc(frame.read_pc());
    frame.write_pc(next);
    let id = frame.read_reg(17);
    let a0 = frame.read_reg(10);
    let a1 = frame.read_reg(11);
    let a2 = frame.read_reg(12);
    (id, [a0, a1, a2])
}
