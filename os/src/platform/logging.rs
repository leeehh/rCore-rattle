//! Compile-time LOG input and formatting for the kernel's selected records.

use log::{Level, LevelFilter, Log, Metadata, Record};

pub(crate) fn ceiling() -> u8 {
    let setting = match option_env!("LOG") {
        Some("TRACE") => LevelFilter::Trace,
        Some("DEBUG") => LevelFilter::Debug,
        Some("INFO") => LevelFilter::Info,
        Some("WARN") => LevelFilter::Warn,
        Some("ERROR") => LevelFilter::Error,
        _ => LevelFilter::Off,
    };
    setting as u8
}

struct KernelLog;

impl Log for KernelLog {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &Record<'_>) {
        let color = match record.level() {
            Level::Trace => 90,
            Level::Debug => 32,
            Level::Info => 34,
            Level::Warn => 93,
            Level::Error => 31,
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

pub(super) fn init() {
    log::set_logger(&KernelLog).unwrap();
    // The shared kernel already applied the ceiling. Emit every request it makes.
    log::set_max_level(LevelFilter::Trace);
}
