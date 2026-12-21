//@ #![dialect(Rust)]
//! Syscall selection and accounting shared by the ecall and trace paths.

//@ #[total]
pub fn counted(id: u64) -> bool
//@ ensures valid { (result ≡ true) ↔ (id < 500) }
{
    id < 500
}

//@ #[total]
pub fn next_count(current: u64) -> u64
//@ ensures count { current < 0xffffffffffffffff → result ≡ current + 1 }
//@ ensures wrap { current ≡ 0xffffffffffffffff → result ≡ 0 }
{
    if current == 0xffff_ffff_ffff_ffff {
        0
    } else {
        current + 1
    }
}

pub const WRITE: u8 = 1;
pub const EXIT: u8 = 2;
pub const YIELD: u8 = 3;
pub const GET_TIME: u8 = 4;
pub const SBRK: u8 = 5;
pub const MUNMAP: u8 = 6;
pub const MMAP: u8 = 7;
pub const TRACE: u8 = 8;

/// Count before dispatch, including non-returning calls and trace itself.
//@ #[total]
pub fn enter<P: crate::hal::Counters>(row: &mut P, id: u64) -> u8
//@ ensures recorded { P-Counters.counts row.new ≡ specs.syscall.recorded (P-Counters.counts row.old) id }
//@ ensures selected { result ≡ specs.syscall.operation id }
{
    if counted(id) {
        let value = row.get_count(id);
        row.put_count(id, next_count(value));
    }
    match id {
        64 => WRITE,
        93 => EXIT,
        124 => YIELD,
        169 => GET_TIME,
        214 => SBRK,
        215 => MUNMAP,
        222 => MMAP,
        410 => TRACE,
        _ => 0,
    }
}

//@ #[total]
pub fn query<P: crate::hal::Counters>(row: &P, id: u64) -> u64
//@ ensures count { result ≡ specs.syscall.at_id (P-Counters.counts row.now) id }
{
    if counted(id) {
        row.get_count(id)
    } else {
        0
    }
}
