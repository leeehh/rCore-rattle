//! RV64 operations at the boundary of the shared kernel.

mod heap_alloc;
mod lang_items;
mod loader;
mod sbi;
mod sync;
mod syscall;
pub(super) mod task;
mod timer;
mod trap;

use crate::hal::{Layout, Platform};
use core::{ops::Range, panic::PanicInfo};

use log::{LevelFilter, Log, Metadata, Record};
pub(crate) use sbi::print;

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
        log::set_logger(&sbi::Console).unwrap();
        log::set_max_level(filter());
    }

    fn layout(&self) -> Layout {
        Layout {
            text: (&raw const stext as u64, &raw const etext as u64),
            rodata: (&raw const srodata as u64, &raw const erodata as u64),
            data: (&raw const sdata as u64, &raw const edata as u64),
            stack: (
                &raw const boot_stack_lower_bound as u64,
                &raw const boot_stack_top as u64,
            ),
            bss: (&raw const sbss as u64, &raw const ebss as u64),
        }
    }

    fn print(&mut self, args: core::fmt::Arguments<'_>) {
        print(args);
    }

    fn init_heap(&mut self) {
        heap_alloc::init_heap();
    }

    fn init_trap(&mut self) {
        trap::init();
    }

    fn image_count(&mut self) -> u64 {
        loader::image_count()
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
