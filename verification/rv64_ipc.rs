//! Only packed into the private regression image.
#![no_std]
#![no_main]

use user_lib::{
    close, dup, exec, fork, mmap, munmap, pipe, println, read, sbrk, syscall, waitpid, write,
    SYSCALL_EXEC, SYSCALL_PIPE,
};

const PAGE: usize = 4096;
const BASE: usize = 0x4000_0000;
const NEXT: usize = BASE + PAGE;
const IMAGE: &str = "rv64_ipc\0";

fn wait(child: isize) {
    let mut status = -1;
    assert_eq!(waitpid(child as usize, &mut status), child);
    assert_eq!(status, 0);
}

// Stage an unaligned pointer vector and a string across different page
// boundaries. An unterminated argument must not replace the current image.
fn exec_test() {
    assert_eq!(mmap(BASE, 3 * PAGE, 3), 0);
    let vector = NEXT - 3;
    let text = NEXT + PAGE - 2;
    unsafe {
        (vector as *mut usize).write_unaligned(text);
        ((vector + 8) as *mut usize).write_unaligned(0);
        core::ptr::copy_nonoverlapping(b"crossed\0".as_ptr(), text as *mut u8, 8);
    }
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        syscall(SYSCALL_EXEC, [IMAGE.as_ptr() as usize, vector, 0]);
        panic!("valid exec failed");
    }
    wait(child);
    let bottom = sbrk(0);
    unsafe { core::ptr::write_bytes(BASE as *mut u8, 65, 3 * PAGE) };
    assert_eq!(exec(IMAGE, &[BASE as *const u8, core::ptr::null()]), -1);
    assert_eq!(sbrk(0), bottom);
    assert_eq!(munmap(BASE, 3 * PAGE), 0);
}

fn endpoints() {
    let out = NEXT - 5;
    assert_eq!(mmap(BASE, PAGE, 3), 0);
    assert_eq!(mmap(NEXT, PAGE, 1), 0);
    unsafe { core::ptr::write_bytes(out as *mut u8, 0xa5, 5) };
    assert_eq!(syscall(SYSCALL_PIPE, [out, 0, 0]), -1);
    for i in out..NEXT {
        assert_eq!(unsafe { (i as *const u8).read_volatile() }, 0xa5);
    }
    assert_eq!(munmap(NEXT, PAGE), 0);
    assert_eq!(mmap(NEXT, PAGE, 3), 0);
    assert_eq!(syscall(SYSCALL_PIPE, [out, 0, 0]), 0);
    let pair = unsafe { (out as *const [usize; 2]).read_unaligned() };
    assert_eq!(pair, [3, 4]);
    assert_eq!(write(pair[0], &[1]), -1);
    assert_eq!(read(pair[1], &mut [0]), -1);
    assert_eq!(close(3), 0);
    assert_eq!(close(4), 0);
    assert_eq!(dup(4), -1);
    assert_eq!(munmap(BASE, PAGE), 0);
    assert_eq!(munmap(NEXT, PAGE), 0);
}

#[no_mangle]
fn main(argc: usize, argv: &[&str]) -> i32 {
    if argc == 1 {
        assert_eq!(argv, ["crossed"]);
        return 0;
    }
    assert_eq!(argc, 3);
    assert_eq!(argv, ["rv64_ipc", "abc", "def"]);
    let mut text = [0; 17];
    assert_eq!(read(0, &mut text), 13);
    assert_eq!(&text[..13], b"Hello, world!");
    assert_eq!(read(0, &mut text), 0);
    exec_test();
    endpoints();
    let mut pair = [0; 2];
    assert_eq!(pipe(&mut pair), 0);
    assert_eq!(pair, [3, 4]);
    assert_eq!(dup(4), 5);
    assert_eq!(close(4), 0);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        close(3);
        let data: [u8; 97] = core::array::from_fn(|i| (i * 31 + 7) as u8);
        assert_eq!(write(5, &data), 97);
        return 0; // Exit releases the last writer, before waitpid.
    }
    close(5);
    let mut data = [0; 112];
    assert_eq!(read(3, &mut data), 97);
    for (i, &byte) in data[..97].iter().enumerate() {
        assert_eq!(byte, (i * 31 + 7) as u8);
    }
    assert_eq!(read(3, &mut data), 0);
    close(3);
    wait(child);
    println!("RV64 argv, stdin, pipe, dup and EOF OK");
    0
}
