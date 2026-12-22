//! A fresh heap is independent of the image that issued exec.
#![no_std]
#![no_main]
extern crate user_lib;
use user_lib::{getpid, println, sbrk};

// Place the target stack beyond the caller's entire expanded heap.
static mut DATA: [u8; 16 * 4096] = [0; 16 * 4096];

#[no_mangle]
fn main() -> i32 {
    let last = unsafe { (&raw mut DATA[16 * 4096 - 1]).read_volatile() };
    assert_eq!(last, 0);
    let bottom = sbrk(0);
    assert!(bottom > 0);
    assert_eq!(sbrk(-1), -1);
    assert_eq!(sbrk(1), bottom);
    assert_eq!(sbrk(-1), bottom + 1);
    println!("image pid={} heap={:#x}", getpid(), bottom);
    0
}
