#![no_std]
#![no_main]
use user_lib::{
    close, dup, exit, fork, pipe, println, read, thread_create, waitpid, waittid, write,
};
fn worker(fd: usize) -> ! {
    let data: [u8; 97] = core::array::from_fn(|i| (i * 31 + 7) as u8);
    exit(write(fd, &data) as i32)
}

/// The child exits while a worker holds the last in-flight writer. A
/// second pipe lets the parent wait for the first byte before cancelling.
fn cancel() -> i32 {
    let mut pair = [0; 2];
    let mut ack = [0; 2];
    assert_eq!(pipe(&mut pair), 0);
    assert_eq!(pipe(&mut ack), 0);
    let [r, w] = pair;
    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 {
        assert_eq!(close(r), 0);
        assert_eq!(close(ack[1]), 0);
        assert!(thread_create(worker as *const () as usize, w) > 0);
        let mut buf = [0];
        assert_eq!(read(ack[0], &mut buf), 1);
        assert_eq!(close(w), 0);
        return 37;
    }
    assert_eq!(close(w), 0);
    assert_eq!(close(ack[0]), 0);
    let mut data = [0; 97];
    assert_eq!(read(r, &mut data[..1]), 1);
    assert_eq!(write(ack[1], &[1]), 1);
    let mut status = 0;
    assert_eq!(waitpid(pid as usize, &mut status), pid);
    assert_eq!(status, 37);
    // A 32-byte ring can be refilled once after the one-byte read.
    let n = read(r, &mut data[1..]);
    assert!(n == 31 || n == 32);
    for i in 0..=n as usize {
        assert_eq!(data[i], (i * 31 + 7) as u8);
    }
    assert_eq!(read(r, &mut data), 0);
    println!("cancelled writer released and pipe drained");
    0
}

#[no_mangle]
fn main(argc: usize, _: &[&str]) -> i32 {
    if argc == 2 {
        return cancel();
    }

    let mut pair = [0; 2];
    assert_eq!(pipe(&mut pair), 0);
    let [r, w] = pair;
    let tid = thread_create(worker as *const () as usize, w);
    assert!(tid > 0);
    let mut data = [0; 112];
    assert_eq!(read(r, &mut data[..1]), 1);
    assert_eq!(close(w), 0);
    assert_eq!(dup(r), w as isize);
    assert_eq!(read(w, &mut data[1..]), 96);
    for i in 0..97 {
        assert_eq!(data[i], (i * 31 + 7) as u8);
    }
    assert_eq!(read(r, &mut data), 0);
    assert_eq!(waittid(tid as usize), 97);
    println!("inflight writer preserved");
    0
}
