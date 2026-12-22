//! RV64 file ABI regression. Built only in the temporary copy of user/.
#![no_std]
#![no_main]

use user_lib::{
    close, exec, fork, fstat, link, mmap, munmap, open, println, read, spawn, sys_openat, syscall,
    unlink, waitpid, write, OpenFlags as F, Stat, StatMode, SYSCALL_FSTAT, SYSCALL_OPENAT,
    SYSCALL_READ, SYSCALL_WRITE,
};

const FILE: &str = "rv64_data\0";
const MAX_NAME: &str = "abcdefghijklmnopqrstuvwxyz1\0";
const TOO_LONG: &str = "abcdefghijklmnopqrstuvwxyz12\0";
const CHILD: &str = "rv64_child\0";

fn descriptor(name: &str, flags: F) -> usize {
    let fd = open(name, flags);
    assert!(fd >= 3);
    fd as usize
}

fn inode(fd: usize, links: u32) -> u64 {
    let mut st = Stat::new();
    assert_eq!(fstat(fd, &mut st), 0);
    assert_eq!(st.dev, 0);
    assert_eq!(st.mode, StatMode::FILE);
    assert_eq!(st.nlink, links);
    assert_ne!(st.ino, 0);
    st.ino
}

fn byte(fd: usize) -> u8 {
    let mut buf = [0];
    assert_eq!(read(fd, &mut buf), 1);
    buf[0]
}

fn stale(fd: usize) {
    assert_eq!(fstat(fd, &mut Stat::new()), -1);
    assert_eq!(read(fd, &mut [0]), -1);
    assert_eq!(write(fd, b"x"), -1);
}

fn names_and_links() {
    for bad in ["\0", ".\0", "..\0", "a/b\0", TOO_LONG] {
        assert_eq!(open(bad, F::CREATE), -1);
        assert_eq!(unlink(bad), -1);
    }
    assert_eq!(sys_openat((-100isize) as usize, FILE, 0x204, 0), -1);
    assert_eq!(open(FILE, F::TRUNC), -1);
    assert_eq!(link(FILE, MAX_NAME), -1);
    let old = descriptor(MAX_NAME, F::CREATE | F::RDWR);
    let id = inode(old, 1);
    assert_eq!(write(old, b"A"), 1);
    assert_eq!(link(MAX_NAME, MAX_NAME), -1);
    assert_eq!(link(MAX_NAME, TOO_LONG), -1);
    assert_eq!(link(MAX_NAME, FILE), 0);
    assert_eq!(link(MAX_NAME, FILE), -1);
    assert_eq!(inode(old, 2), id);
    let alias = descriptor(FILE, F::RDONLY);
    assert_eq!(inode(alias, 2), id);
    assert_eq!(write(alias, b"B"), -1);
    assert_eq!(unlink(MAX_NAME), 0);
    assert_eq!(unlink(MAX_NAME), -1);
    assert_eq!(open(MAX_NAME, F::RDONLY), -1);
    assert_eq!(inode(old, 1), id);
    assert_eq!(write(old, b"B"), 1);
    assert_eq!(byte(alias), b'A');
    assert_eq!(byte(alias), b'B');
    assert_eq!(close(alias), 0);
    assert_eq!(close(alias), -1);

    assert_eq!(unlink(FILE), 0);
    stale(old);
    let fresh = descriptor(FILE, F::CREATE | F::WRONLY);
    assert_eq!(fresh, alias);
    assert_eq!(inode(fresh, 1), id);
    assert_eq!(read(fresh, &mut [0]), -1);
    assert_eq!(write(fresh, b"new"), 3);
    stale(old);
    let check = descriptor(FILE, F::RDONLY);
    let mut bytes = [0; 4];
    assert_eq!(read(check, &mut bytes), 3);
    assert_eq!(&bytes, b"new\0");
    for fd in [check, fresh, old] {
        assert_eq!(close(fd), 0);
    }
    assert_eq!(unlink(FILE), 0);
}

fn expect_child(pid: isize, expected: i32) {
    assert!(pid > 0);
    let mut code = -1;
    assert_eq!(waitpid(pid as usize, &mut code), pid);
    assert_eq!(code, expected);
}

fn offsets() {
    let writer = descriptor(FILE, F::CREATE | F::WRONLY);
    assert_eq!(write(writer, b"abcdef"), 6);
    assert_eq!(close(writer), 0);
    let shared = descriptor(FILE, F::RDWR);
    assert_eq!(shared, 3);
    let other = descriptor(FILE, F::RDONLY);
    assert_eq!(byte(shared), b'a');
    assert_eq!(byte(other), b'a');
    let pid = fork();
    if pid == 0 {
        assert_eq!(byte(shared), b'b');
        assert_eq!(close(shared), 0);
        user_lib::exit(0);
    }
    expect_child(pid, 0);
    assert_eq!(byte(shared), b'c');
    assert_eq!(byte(other), b'b');
    let pid = fork();
    if pid == 0 {
        exec(CHILD, &[core::ptr::null()]);
        user_lib::exit(-1);
    }
    expect_child(pid, 4);
    assert_eq!(byte(shared), b'e');
    expect_child(spawn(CHILD), 3);
    assert_eq!(byte(shared), b'f');

    // Truncate through another open description. The old cursor stays at 6.
    let reset = descriptor(FILE, F::RDWR | F::TRUNC);
    assert_eq!(inode(reset, 1), inode(shared, 1));
    assert_eq!(read(reset, &mut [0]), 0);
    assert_eq!(write(reset, b"x"), 1);
    assert_eq!(read(shared, &mut [0]), 0);
    assert_eq!(write(shared, b""), 0);
    assert_eq!(read(reset, &mut [0]), 0);
    assert_eq!(write(shared, b"!"), 1);
    let check = descriptor(FILE, F::RDONLY);
    let mut bytes = [0xff; 8];
    assert_eq!(read(check, &mut bytes), 7);
    assert_eq!(&bytes, b"x\0\0\0\0\0!\xff");
    let created = descriptor(FILE, F::CREATE | F::RDWR);
    assert_eq!(inode(created, 1), inode(shared, 1));
    assert_eq!(read(created, &mut [0]), 0);
    for fd in [created, check, reset, other, shared] {
        assert_eq!(close(fd), 0);
    }
    assert_eq!(unlink(FILE), 0);
}

const PAGE: usize = 4096;
const BASE: usize = 0x1000_0000;
const NEXT: usize = BASE + PAGE;

fn put(addr: usize, value: u8) {
    unsafe { (addr as *mut u8).write_volatile(value) }
}

fn get(addr: usize) -> u8 {
    unsafe { (addr as *const u8).read_volatile() }
}

fn fragmented_io() {
    // Allocate a third page between the frames backing BASE and NEXT.
    let gap = NEXT + PAGE;
    assert_eq!(mmap(BASE, PAGE, 3), 0);
    assert_eq!(mmap(gap, PAGE, 3), 0);
    put(gap, 0x5a);
    let src = NEXT - 2;
    let dst = NEXT - 3;
    let record = NEXT - 13;
    let writer = descriptor(FILE, F::CREATE | F::WRONLY);
    let reader = descriptor(FILE, F::RDONLY);
    let id = inode(reader, 1);
    put(src, b'q');
    put(src + 1, b'q');
    assert_eq!(
        syscall(SYSCALL_OPENAT, [(-100isize) as usize, src, 0x200]),
        -1
    );
    assert_eq!(syscall(SYSCALL_WRITE, [writer, src, 6]), -1);
    assert_eq!(read(reader, &mut [0]), 0);

    assert_eq!(mmap(NEXT, PAGE, 3), 0);
    for (i, b) in FILE.as_bytes().iter().enumerate() {
        put(src + i, *b);
    }
    let fd = syscall(SYSCALL_OPENAT, [(-100isize) as usize, src, 0]);
    assert!(fd >= 3);
    assert_eq!(inode(fd as usize, 1), id);
    assert_eq!(close(fd as usize), 0);
    for (i, b) in b"abcdef".iter().enumerate() {
        put(src + i, *b);
    }
    assert_eq!(syscall(SYSCALL_WRITE, [writer, src, 6]), 6);
    assert_eq!(munmap(NEXT, PAGE), 0);
    assert_eq!(mmap(NEXT, PAGE, 1), 0);
    for addr in record - 1..NEXT {
        put(addr, 0xa5);
    }
    // A read-only second page must reject both copies before the first byte.
    assert_eq!(syscall(SYSCALL_READ, [reader, dst, 6]), -1);
    assert_eq!(syscall(SYSCALL_FSTAT, [reader, record, 0]), -1);
    for addr in record - 1..NEXT {
        assert_eq!(get(addr), 0xa5);
    }
    assert_eq!(munmap(NEXT, PAGE), 0);
    assert_eq!(mmap(NEXT, PAGE, 3), 0);
    assert_eq!(syscall(SYSCALL_READ, [reader, dst, 8]), 6);
    for (i, b) in b"abcdef".iter().enumerate() {
        assert_eq!(get(dst + i), *b);
    }
    assert_eq!(get(dst + 6), 0);
    assert_eq!(read(reader, &mut [0]), 0);

    // Split the inode number itself and compare every byte of the ABI.
    let mut expected = [0u8; 80];
    expected[8..16].copy_from_slice(&id.to_le_bytes());
    expected[16..20].copy_from_slice(&0o100000u32.to_le_bytes());
    expected[20..24].copy_from_slice(&1u32.to_le_bytes());
    for addr in record - 1..=record + 80 {
        put(addr, 0xa5);
    }
    assert_eq!(syscall(SYSCALL_FSTAT, [reader, record, 0]), 0);
    for (i, b) in expected.iter().enumerate() {
        assert_eq!(get(record + i), *b);
    }
    assert_eq!(get(record - 1), 0xa5);
    assert_eq!(get(record + 80), 0xa5);
    assert_eq!(get(gap), 0x5a);
    for page in [NEXT, gap, BASE] {
        assert_eq!(munmap(page, PAGE), 0);
    }
    assert_eq!(close(writer), 0);
    assert_eq!(close(reader), 0);
    assert_eq!(unlink(FILE), 0);
}

// Encode both bytes of the block number so block 256 cannot alias block 0.
fn pattern(i: usize, j: usize) -> u8 {
    (i.to_le_bytes()[j % 2]).wrapping_add((j * 17) as u8)
}

fn indirect_blocks() {
    // 27 direct + 128 single + 128 double + one in the next indirect block.
    const BLOCKS: usize = 284;
    let mut block = [0u8; 512];
    let writer = descriptor(FILE, F::CREATE | F::WRONLY);
    for i in 0..BLOCKS {
        for (j, b) in block.iter_mut().enumerate() {
            *b = pattern(i, j);
        }
        assert_eq!(write(writer, &block), 512);
    }
    assert_eq!(close(writer), 0);
    let reader = descriptor(FILE, F::RDONLY);
    for i in 0..BLOCKS {
        assert_eq!(read(reader, &mut block), 512);
        for (j, b) in block.iter().enumerate() {
            assert_eq!(*b, pattern(i, j));
        }
    }
    assert_eq!(read(reader, &mut block), 0);
    assert_eq!(close(reader), 0);
    assert_eq!(unlink(FILE), 0);
}

// A partial ELF has a valid header, but its program table is absent.
// Neither spawn nor exec may publish it or consume the caller's FD.
fn incomplete_image() {
    let source = descriptor(CHILD, F::RDONLY);
    let mut header = [0; 64];
    assert_eq!(read(source, &mut header), 64);
    assert_eq!(close(source), 0);
    let fd = descriptor(FILE, F::CREATE | F::RDWR);
    assert_eq!(write(fd, &header), 64);
    assert_eq!(spawn(FILE), -1);
    assert_eq!(exec(FILE, &[core::ptr::null()]), -1);
    assert_eq!(write(fd, b"."), 1);
    assert_eq!(close(fd), 0);
    assert_eq!(unlink(FILE), 0);
}

#[no_mangle]
fn main() -> i32 {
    names_and_links();
    offsets();
    incomplete_image();
    fragmented_io();
    indirect_blocks();
    println!("RV64 files, offsets, generations, buffers and 284 blocks OK");
    0
}
