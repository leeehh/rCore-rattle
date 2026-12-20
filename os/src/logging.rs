//! Compile-time LOG selection with the chapter's console colors.

use log::{Level, LevelFilter, Log, Metadata, Record};

struct KernelLog;

impl Log for KernelLog {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        let ceiling = match option_env!("LOG") {
            Some("TRACE") => LevelFilter::Trace,
            Some("DEBUG") => LevelFilter::Debug,
            Some("INFO") => LevelFilter::Info,
            Some("WARN") => LevelFilter::Warn,
            Some("ERROR") => LevelFilter::Error,
            _ => LevelFilter::Off,
        };
        crate::shared::boot::enabled(metadata.level() as u8, ceiling as u8)
    }

    fn log(&self, record: &Record<'_>) {
        if self.enabled(record.metadata()) {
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
    }

    fn flush(&self) {}
}

pub fn init() {
    log::set_logger(&KernelLog).unwrap();
    // Route all five levels through the same verified filter.
    log::set_max_level(LevelFilter::Trace);
}
