//! Allocation-free formatted output, also usable before logger initialization.

use core::fmt::{self, Write};

struct Console;

impl Write for Console {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        text.chars().for_each(crate::sbi::putchar);
        Ok(())
    }
}

pub fn line(args: fmt::Arguments<'_>) {
    Console.write_fmt(args).unwrap();
    crate::sbi::putchar('\n');
}

macro_rules! println {
    ($($args:tt)*) => { $crate::console::line(format_args!($($args)*)) };
}
