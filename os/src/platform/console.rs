//! Allocation-free formatted output, also usable before logger initialization.

use core::fmt::{self, Write};

struct Console;

impl Write for Console {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        text.chars().for_each(super::sbi::putchar);
        Ok(())
    }
}

pub(super) fn line(args: fmt::Arguments<'_>) {
    Console.write_fmt(args).unwrap();
    super::sbi::putchar('\n');
}

macro_rules! println {
    ($($args:tt)*) => { $crate::platform::console::line(format_args!($($args)*)) };
}
