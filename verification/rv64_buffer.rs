//! Run inside a temporary copy of user/ under the ch4-rattle kernel.
#![no_std]
#![no_main]

extern crate user_lib;
use core::convert::TryInto;

use user_lib::{count_syscall, mmap, munmap, println, syscall, trace_read, trace_write, yield_};
use user_lib::{SYSCALL_GETTIMEOFDAY, SYSCALL_WRITE};

const PAGE: usize = 4096;
const BASE: usize = 0x1000_0000;
const NEXT: usize = BASE + PAGE;
const TS: usize = NEXT - 6;

fn byte(addr: usize) -> u8 {
    trace_read(addr as *const u8).unwrap()
}

#[no_mangle]
fn main() -> i32 {
    // The unaligned destination straddles two separately allocated areas.
    assert_eq!(mmap(BASE, PAGE, 3), 0);
    assert_eq!(mmap(NEXT, PAGE, 1), 0);
    for addr in TS - 1..NEXT {
        assert_eq!(trace_write(addr as *const u8, 0xa5), 0);
    }
    assert_eq!(syscall(SYSCALL_GETTIMEOFDAY, [TS, 0, 0]), -1);
    for addr in TS - 1..NEXT {
        assert_eq!(byte(addr), 0xa5);
    }
    for addr in NEXT..TS + 16 {
        assert_eq!(byte(addr), 0);
    }
    assert_eq!(munmap(BASE, 2 * PAGE), -1);
    assert_eq!(munmap(NEXT, PAGE), 0);
    assert_eq!(syscall(SYSCALL_WRITE, [1, TS, 16]), -1);
    // Keep a third frame live between the original and new destination.
    assert_eq!(mmap(NEXT + PAGE, PAGE, 3), 0);
    assert_eq!(mmap(NEXT, PAGE, 3), 0);
    assert_eq!(trace_write((TS + 16) as *const u8, 0x5a), 0);
    assert_eq!(yield_(), 0);
    assert_eq!(syscall(SYSCALL_GETTIMEOFDAY, [TS, 0, 0]), 0);
    assert_eq!(count_syscall(SYSCALL_GETTIMEOFDAY), 2);
    let mut stamp = [0; 16];
    for (i, b) in stamp.iter_mut().enumerate() {
        *b = byte(TS + i);
    }
    let micros = u64::from_le_bytes(stamp[8..].try_into().unwrap());
    assert!(micros < 1_000_000);
    assert_eq!(byte(TS - 1), 0xa5);
    assert_eq!(byte(TS + 16), 0x5a);
    assert_eq!(munmap(BASE, PAGE), 0);
    assert_eq!(trace_read(TS as *const u8), None);
    assert_eq!(mmap(BASE, PAGE, 3), 0);
    assert_eq!(byte(TS), 0);
    println!("Test ch4 cross-page buffer OK!");
    0
}
