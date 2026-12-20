//! SiFive test device on QEMU's virt board.

use core::arch::asm;

const TEST_DEVICE: *mut u32 = 0x10_0000 as *mut u32;

pub(super) fn request_exit(command: u32) {
    // SAFETY: the virt board has a 32-bit test register at this address.
    unsafe { TEST_DEVICE.write_volatile(command) };
}

pub(crate) fn wait() -> ! {
    // The panic handler also uses this path. Never panic again if the device
    // did not stop the machine.
    loop {
        unsafe { asm!("wfi", options(nomem, nostack)) };
    }
}
