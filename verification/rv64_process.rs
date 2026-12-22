//! This file is built only in a temporary copy of user/.
#![no_std]
#![no_main]
extern crate user_lib;
use user_lib::{
    exec, fork, mmap, munmap, println, sbrk, syscall, waitpid, yield_, SYSCALL_EXEC,
    SYSCALL_GETTIMEOFDAY, SYSCALL_SPAWN, SYSCALL_WAITPID, SYSCALL_WRITE,
};

const PAGE: usize = 4096;
const BASE: usize = 0x1000_0000;
const NEXT: usize = BASE + PAGE;

fn put(ptr: usize, x: u8) {
    unsafe { (ptr as *mut u8).write_volatile(x) }
}
fn get(ptr: usize) -> u8 {
    unsafe { (ptr as *const u8).read_volatile() }
}

#[no_mangle]
fn main() -> i32 {
    assert_eq!(mmap(BASE, PAGE, 3), 0);
    assert_eq!(mmap(NEXT, PAGE, 1), 0);
    assert_eq!(munmap(BASE, 2 * PAGE), -1);
    assert_eq!(syscall(user_lib::SYSCALL_READ, [0, NEXT, 1]), -1);
    for a in NEXT - 7..NEXT {
        put(a, 0xa5);
    }
    assert_eq!(syscall(SYSCALL_GETTIMEOFDAY, [NEXT - 6, 0, 0]), -1);
    for a in NEXT - 7..NEXT {
        assert_eq!(get(a), 0xa5);
    }
    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 {
        assert_eq!(get(NEXT - 1), 0xa5);
        put(NEXT - 1, 0x5a);
        return -233;
    }
    // A denied partial write must not lose the zombie or touch the first page.
    loop {
        let result = syscall(SYSCALL_WAITPID, [pid as usize, NEXT - 2, 0]);
        if result == -2 {
            yield_();
            continue;
        }
        assert_eq!(result, -1);
        break;
    }
    assert_eq!(get(NEXT - 1), 0xa5);
    assert_eq!(get(NEXT - 2), 0xa5);
    assert_eq!(munmap(NEXT, PAGE), 0);
    assert_eq!(syscall(SYSCALL_WRITE, [1, NEXT - 1, 4]), -1);
    assert_eq!(syscall(SYSCALL_SPAWN, [NEXT, 0, 0]), -1);
    assert_eq!(mmap(NEXT + PAGE, PAGE, 3), 0);
    assert_eq!(mmap(NEXT, PAGE, 3), 0);
    assert_eq!(syscall(SYSCALL_WAITPID, [pid as usize, NEXT - 2, 0]), pid);
    let status = [get(NEXT - 2), get(NEXT - 1), get(NEXT), get(NEXT + 1)];
    assert_eq!(i32::from_le_bytes(status), -233);
    assert_eq!(get(NEXT - 3), 0xa5);
    assert_eq!(get(NEXT + 2), 0);
    assert_eq!(syscall(SYSCALL_WAITPID, [pid as usize, NEXT - 2, 0]), -1);
    assert_eq!(syscall(SYSCALL_GETTIMEOFDAY, [NEXT - 6, 0, 0]), 0);
    assert_eq!(get(NEXT - 7), 0xa5);
    assert_eq!(get(NEXT + 10), 0);
    // Exhaust the 128 MiB virt guest. A subsequent request must see an empty range.
    let area = 0x1800_0000;
    assert_eq!(mmap(area, 128 * 1024 * 1024, 3), -1);
    assert_eq!(mmap(area, PAGE, 3), 0);
    assert_eq!(get(area), 0);
    put(area, 0x55);
    assert_eq!(munmap(area, PAGE), 0);
    // The console accepts a single UTF-8 character spanning two pages.
    for (i, b) in "界\n".as_bytes().iter().enumerate() {
        put(NEXT - 1 + i, *b);
    }
    assert_eq!(syscall(SYSCALL_WRITE, [1, NEXT - 1, 4]), 4);
    // Force the NUL-terminated name across two discontiguous user frames.
    let name = NEXT - 3;
    for (i, b) in b"rv64_image\0".iter().enumerate() {
        put(name + i, *b);
    }
    let child = syscall(SYSCALL_SPAWN, [name, 0, 0]);
    assert_eq!(pid, child);
    let mut code = 1;
    assert_eq!(waitpid(child as usize, &mut code), child);
    assert_eq!(code, 0);
    let old = sbrk(0);
    // A collision in the second new heap page must not publish the first.
    let middle = old as usize + PAGE;
    assert_eq!(mmap(middle, PAGE, 3), 0);
    put(middle, 0x76);
    assert_eq!(sbrk(3 * PAGE as i32), -1);
    assert_eq!(sbrk(0), old);
    assert_eq!(get(middle), 0x76);
    assert_eq!(munmap(middle, PAGE), 0);
    assert_eq!(sbrk(3 * PAGE as i32), old);
    assert_eq!(exec("missing_image\0", &[core::ptr::null()]), -1);
    assert_eq!(sbrk(0), old + 3 * PAGE as isize);
    println!("caller heap={:#x}", old);
    println!("isolated fork, wait retry and PID reuse OK");
    // Malformed argv must leave the expanded old heap installed.
    assert_eq!(syscall(SYSCALL_EXEC, [name, 0, 0]), -1);
    assert_eq!(syscall(SYSCALL_EXEC, [name, usize::MAX - 3, 0]), -1);
    assert_eq!(sbrk(0), old + 3 * PAGE as isize);
    let argv = [core::ptr::null::<u8>()];
    syscall(SYSCALL_EXEC, [name, argv.as_ptr() as usize, 0]);
    -1
}
