//! rv64_files forks and execs this ELF, then spawns it independently.
#![no_std]
#![no_main]

use user_lib::{close, open, read, OpenFlags};

#[no_mangle]
fn main() -> i32 {
    let mut byte = [0];
    match read(3, &mut byte) {
        1 => {
            // exec kept the parent's descriptor and its cursor at offset 3.
            assert_eq!(byte[0], b'd');
            assert_eq!(close(3), 0);
            4
        }
        -1 => {
            // spawn gave us a fresh table with only standard descriptors.
            assert_eq!(open("rv64_data\0", OpenFlags::RDONLY), 3);
            assert_eq!(read(3, &mut byte), 1);
            assert_eq!(byte[0], b'a');
            assert_eq!(close(3), 0);
            3
        }
        _ => panic!("unexpected file offset"),
    }
}
