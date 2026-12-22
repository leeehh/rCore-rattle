//! RustSBI legacy console extension.

use core::arch::asm;
use core::fmt::{self, Write};

fn putchar(ch: u8) {
    // Legacy console_putchar takes one argument in a0 and extension ID 1 in a7.
    unsafe {
        asm!(
            "ecall",
            inlateout("a0") ch as usize => _,
            in("a1") 0usize,
            in("a2") 0usize,
            in("a6") 0usize,
            in("a7") 1usize,
            options(nostack),
        );
    }
}

pub(super) fn put_bytes(bytes: &[u8]) {
    bytes.iter().copied().for_each(putchar);
}

pub(super) struct Console;

impl Write for Console {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        put_bytes(text.as_bytes());
        Ok(())
    }
}

pub(crate) fn print(args: fmt::Arguments<'_>) {
    Console.write_fmt(args).unwrap();
}

/// SBI v0.1 absolute timer. A successful request also clears STIP.
#[inline(never)]
#[no_mangle]
pub(super) extern "C" fn set_timer(deadline: u64) {
    let result: i64;
    unsafe {
        asm!("ecall", in("a7") 0usize, in("a6") 0usize, inlateout("a0") deadline => result,
             options(nostack));
    }
    assert_eq!(result, 0, "SBI set_timer");
}

#[inline(never)]
#[no_mangle]
pub(super) extern "C" fn shutdown(extension: u32) -> ! {
    unsafe {
        asm!("ecall", in("a7") extension as usize, in("a6") 0usize,
             inlateout("a0") 0usize => _, inlateout("a1") 0usize => _, options(nostack));
    }
    // A failed SRST must not recursively enter the panic handler.
    loop {
        unsafe { asm!("wfi", options(nostack, nomem)) }
    }
}

/// Legacy SBI getchar reports an empty input stream with all bits set.
impl crate::hal::Input for Console {
    fn poll(&mut self) -> u64 {
        let value: u64;
        unsafe {
            asm!("ecall", in("a7") 2usize, in("a6") 0usize, inlateout("a0") 0u64 => value, options(nostack));
        }
        value
    }
}
