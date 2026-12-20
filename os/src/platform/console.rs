// Common rCore console macros. The default output also works during panic.

// Use the global console unless the caller has a platform handle in scope.
macro_rules! console_out {
    ($args:expr) => {
        $crate::platform::print($args)
    };
}

// Bind output to the current boot, without storing a global mutable reference.
macro_rules! with_console {
    ($port:ident, $body:block) => {{
        macro_rules! console_out {
            ($args:expr) => {
                $port.print($args)
            };
        }
        $body
    }};
}

/// Print formatted text to the console.
#[macro_export]
macro_rules! print {
    ($fmt:literal $(, $($arg:tt)+)?) => {{
        console_out!(format_args!($fmt $(, $($arg)+)?))
    }};
}

/// Print formatted text followed by a newline.
#[macro_export]
macro_rules! println {
    () => {
        $crate::print!("\n")
    };
    ($fmt:literal $(, $($arg:tt)+)?) => {{
        console_out!(format_args!(concat!($fmt, "\n") $(, $($arg)+)?))
    }};
}
