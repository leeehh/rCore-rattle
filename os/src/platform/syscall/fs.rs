//! File and filesystem-related syscalls.

use crate::hal::walk::Output;
use crate::kernel::mm::walk;
use crate::platform::mm::PageTable;
use crate::platform::task::current_user_token;

const FD_STDOUT: usize = 1;

struct Stdout;

impl Output for Stdout {
    fn fragment(&mut self, pa: u64, n: u64) {
        // The single-hart kernel cannot switch tasks here. Borrow only the
        // checked, page-local fragment for the duration of the print.
        let bytes = unsafe { core::slice::from_raw_parts(pa as *const u8, n as usize) };
        print!("{}", core::str::from_utf8(bytes).unwrap());
    }
}

/// Validate the whole buffer before printing any of its page fragments.
pub fn sys_write(fd: usize, buf: *const u8, len: usize) -> isize {
    trace!("kernel: sys_write");
    if fd != FD_STDOUT {
        panic!("Unsupported fd in sys_write!");
    }
    let table = PageTable::from_token(current_user_token());
    if walk::write(&table, &mut Stdout, table.root(), buf as u64, len as u64) {
        len as isize
    } else {
        -1
    }
}
