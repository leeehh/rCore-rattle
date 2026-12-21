//! Chapter 3 entry on a single RV64 hart.
#![no_std]
#![no_main]
#![feature(never_type, alloc_error_handler)]
#![deny(missing_docs, warnings)]

use core::fmt::Arguments;
use platform::print as print_global;

// The real board never returns from an exit request.
type Exit = !;

mod hal;
#[macro_use]
mod kernel;
mod platform;

core::arch::global_asm!(include_str!("entry.asm"));
core::arch::global_asm!(include_str!("link_app.S"));

/// Enter the kernel on the boot stack.
///
/// # Safety
/// The assembly entry must call this exactly once, with exclusive access to
/// the BSS and no live globals in it.
#[no_mangle]
pub unsafe extern "C" fn rust_main() -> ! {
    // SAFETY: the boot hart has the exclusive access required above.
    let (mut port, start, end) = unsafe { platform::Rv64::at_boot() };
    let total = kernel::boot::run(&mut port, start, end, platform::ceiling());
    platform::task::start(total)
}
