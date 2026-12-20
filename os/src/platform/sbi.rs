//! RustSBI legacy console extension.

use core::arch::asm;

pub(super) fn putchar(ch: char) {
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
