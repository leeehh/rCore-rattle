//! Only packed into the private regression image.
#![no_std]
#![no_main]

use user_lib::{close, dup, fork, pipe, println, read, waitpid, write};

fn wait(child: isize) {
    let mut status = -1;
    assert_eq!(waitpid(child as usize, &mut status), child);
    assert_eq!(status, 0);
}

#[no_mangle]
fn main(argc: usize, argv: &[&str]) -> i32 {
    assert_eq!(argc, 3);
    assert_eq!(argv, ["rv64_ipc", "abc", "def"]);
    let mut text = [0; 17];
    assert_eq!(read(0, &mut text), 13);
    assert_eq!(&text[..13], b"Hello, world!");
    assert_eq!(read(0, &mut text), 0);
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
