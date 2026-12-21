//! Chapter 4 entry on a single RV64 hart using Sv39.
#![no_std]
#![no_main]
#![feature(never_type, alloc_error_handler)]
#![deny(missing_docs, warnings)]

#[macro_use]
extern crate bitflags;
#[macro_use]
extern crate log;
extern crate alloc;

use core::fmt::Arguments;
use platform::print as print_global;

type Exit = !;
mod hal;
#[macro_use]
mod kernel;
pub mod platform;

core::arch::global_asm!(include_str!("entry.asm"));
core::arch::global_asm!(include_str!("link_app.S"));

/// # Safety
/// Called once on the boot stack before any live globals exist in the BSS.
#[no_mangle]
pub unsafe extern "C" fn rust_main() -> ! {
    let (mut board, start, end) = unsafe { platform::Rv64::at_boot() };
    let total = kernel::boot::run(&mut board, start, end, platform::ceiling());
    platform::start(board, total)
}
