//! RV64 operations at the boundary of the shared kernel.

mod action;
pub mod config;
pub(crate) mod drivers;
pub(crate) mod fs;
mod lang_items;
pub mod mm;
mod sbi;
pub mod sync;
pub mod syscall;
pub mod task;
pub mod timer;
pub mod trap;

use crate::hal::{Layout, Platform};
use core::{ops::Range, panic::PanicInfo};

use log::{LevelFilter, Log, Metadata, Record};
pub(crate) use sbi::print;

// Linker symbols denote endpoints. Never read the bytes at the symbols.
unsafe extern "C" {
    fn stext();
    fn etext();
    fn srodata();
    fn erodata();
    fn sdata();
    fn edata();
    fn boot_stack_lower_bound();
    fn boot_stack_top();
    fn sbss();
    fn ebss();
}

pub(super) struct Rv64<'a> {
    unwritten: Range<u64>,
    panic: Option<&'a PanicInfo<'a>>,
}

impl Rv64<'static> {
    /// # Safety
    /// Only the boot hart may take this range, once before global initialization.
    pub(super) unsafe fn at_boot() -> (Self, u64, u64) {
        let start = sbss as *const () as u64;
        let end = ebss as *const () as u64;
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
        log::set_logger(&sbi::Console).unwrap();
        log::set_max_level(filter());
    }

    fn layout(&self) -> Layout {
        Layout {
            text: (stext as *const () as u64, etext as *const () as u64),
            rodata: (srodata as *const () as u64, erodata as *const () as u64),
            data: (sdata as *const () as u64, edata as *const () as u64),
            stack: (
                boot_stack_lower_bound as *const () as u64,
                boot_stack_top as *const () as u64,
            ),
            bss: (sbss as *const () as u64, ebss as *const () as u64),
        }
    }

    fn print(&mut self, args: core::fmt::Arguments<'_>) {
        print(args);
    }

    fn init_heap(&mut self) {
        mm::init_allocators();
    }

    fn activate_kernel(&mut self) {
        mm::activate_kernel();
        println!("[kernel] back to world!");
        mm::remap_test();
    }

    fn init_trap(&mut self) {
        trap::init();
    }

    fn arm_timer(&mut self) {
        crate::kernel::timer::init(&mut timer::Timer);
    }

    fn mount(&mut self) {
        fs::list_apps();
    }

    fn create_init(&mut self) {
        task::add_initproc();
    }

    fn sync_stacks(&mut self) {
        unsafe { core::arch::asm!("sfence.vma", options(nostack)) };
    }

    fn report_panic(&mut self) {
        match self.panic {
            Some(info) => lang_items::report(info),
            None => println!("[kernel] Panicked"),
        }
    }

    fn request_exit(&mut self, command: u32) -> ! {
        sbi::shutdown(command)
    }
}

fn filter() -> LevelFilter {
    match option_env!("LOG") {
        Some("TRACE") => LevelFilter::Trace,
        Some("DEBUG") => LevelFilter::Debug,
        Some("INFO") => LevelFilter::Info,
        Some("WARN") => LevelFilter::Warn,
        Some("ERROR") => LevelFilter::Error,
        _ => LevelFilter::Off,
    }
}

pub(crate) fn ceiling() -> u8 {
    filter() as u8
}

// Runtime syscall diagnostics use the same ANSI palette as the boot log.
impl Log for sbi::Console {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &Record<'_>) {
        let color = match record.level() {
            log::Level::Error => 31,
            log::Level::Warn => 93,
            log::Level::Info => 34,
            log::Level::Debug => 32,
            log::Level::Trace => 90,
        };
        println!(
            "\x1b[{}m[{:>5}] {}\x1b[0m",
            color,
            record.level(),
            record.args()
        );
    }

    fn flush(&self) {}
}

pub(crate) fn start(_board: Rv64<'_>) -> ! {
    task::run_tasks()
}
