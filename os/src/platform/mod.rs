//! RV64 operations at the boundary of the shared kernel.

#[macro_use]
mod console;
mod lang_items;
mod logging;
mod qemu;
mod sbi;

use crate::hal::{Platform, Section};
use core::{ops::Range, panic::PanicInfo};

pub(super) use logging::ceiling;
pub(super) use qemu::wait;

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

pub(super) struct Rv64<'a> {
    unwritten: Range<u64>,
    panic: Option<&'a PanicInfo<'a>>,
}

impl Rv64<'static> {
    /// # Safety
    /// Only the boot hart may take this range, once before global initialization.
    pub(super) unsafe fn at_boot() -> (Self, u64, u64) {
        let start = &raw const sbss as u64;
        let end = &raw const ebss as u64;
        let port = Self {
            unwritten: start..end,
            panic: None,
        };
        (port, start, end)
    }
}

impl Platform for Rv64<'_> {
    fn write(&mut self, address: u64, value: u8) {
        let expected = self.unwritten.next();
        assert!(value == 0 && expected == Some(address));
        // SAFETY: the port owns only the unwritten suffix of [sbss, ebss).
        // The linker places this exclusive range above the active stack.
        unsafe { (address as *mut u8).write_volatile(value) };
    }

    fn init_log(&mut self, selected: u8) {
        assert!(self.unwritten.is_empty() && selected == ceiling());
        logging::init();
    }

    fn greet(&mut self) {
        println!("[kernel] Hello, world!");
    }

    fn log(&mut self, section: Section) {
        match section {
            Section::Text => log::trace!(
                "[kernel] .text [{:p}, {:p})",
                &raw const stext,
                &raw const etext
            ),
            Section::Rodata => log::debug!(
                "[kernel] .rodata [{:p}, {:p})",
                &raw const srodata,
                &raw const erodata
            ),
            Section::Data => log::info!(
                "[kernel] .data [{:p}, {:p})",
                &raw const sdata,
                &raw const edata
            ),
            Section::Stack => log::warn!(
                "[kernel] boot_stack top=bottom={:p}, lower_bound={:p}",
                &raw const boot_stack_top,
                &raw const boot_stack_lower_bound
            ),
            Section::Bss => log::error!(
                "[kernel] .bss [{:p}, {:p})",
                &raw const sbss,
                &raw const ebss
            ),
        }
    }

    fn report_panic(&mut self) {
        match self.panic {
            Some(info) => lang_items::report(info),
            None => println!("[kernel] Panicked"),
        }
    }

    fn request_exit(&mut self, command: u32) {
        qemu::request_exit(command);
    }
}
