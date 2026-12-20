//! Chapter 1. Execute the shared boot plan with an RV64 stack, SBI and QEMU.
#![no_std]
#![no_main]
#![deny(missing_docs, warnings)]

#[macro_use]
mod console;
#[path = "boards/qemu.rs"]
mod board;
mod lang_items;
mod logging;
mod sbi;
mod shared;

use core::arch::global_asm;
use shared::{boot, boot::Action, bss};

global_asm!(include_str!("entry.asm"));

// Linker symbols denote endpoints. Never read the bytes at the symbols.
unsafe extern "C" {
    static stext: u8;
    static etext: u8;
    static srodata: u8;
    static erodata: u8;
    static sdata: u8;
    static edata: u8;
    static boot_stack_lower_bound: u8;
    static boot_stack_top: u8;
    static sbss: u8;
    static ebss: u8;
}

fn clear_bss() {
    let start = &raw const sbss as u64;
    let end = &raw const ebss as u64;
    for offset in 0..bss::clear_len(start, end) {
        let address = bss::byte_at(start, end, offset);
        // SAFETY: the linker reserves [sbss, ebss) exclusively for the BSS,
        // above the active stack. No global is in use during single-hart boot.
        unsafe { (address as *mut u8).write_volatile(0) };
    }
}

/// First Rust instruction after the assembly entry has set the stack pointer.
#[no_mangle]
pub extern "C" fn rust_main() -> ! {
    let (actions, status) = boot::plan();
    for action in actions {
        match action {
            Action::ClearBss => clear_bss(),
            Action::InitLog => logging::init(),
            Action::Greet => println!("[kernel] Hello, world!"),
            Action::Text => log::trace!(
                "[kernel] .text [{:p}, {:p})",
                &raw const stext,
                &raw const etext
            ),
            Action::Rodata => log::debug!(
                "[kernel] .rodata [{:p}, {:p})",
                &raw const srodata,
                &raw const erodata
            ),
            Action::Data => log::info!(
                "[kernel] .data [{:p}, {:p})",
                &raw const sdata,
                &raw const edata
            ),
            Action::Stack => log::warn!(
                "[kernel] boot_stack top=bottom={:p}, lower_bound={:p}",
                &raw const boot_stack_top,
                &raw const boot_stack_lower_bound
            ),
            Action::Bss => log::error!(
                "[kernel] .bss [{:p}, {:p})",
                &raw const sbss,
                &raw const ebss
            ),
        }
    }
    board::exit(status)
}
