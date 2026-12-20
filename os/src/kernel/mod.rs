//@ #![dialect(Rust)]
//! Production kernel control flow, compiled both for RV64 and for verification.

#[macro_use]
mod console;

pub mod boot;
pub mod bss;
pub mod exit;
pub mod logging;
pub mod panic;

use crate::hal::Platform;

/// Boot messages are emitted in order. The stack is printed top first.
//@ #[total]
fn print_boot_info<P: Platform>(port: &mut P, ceiling: u8)
//@ requires initialized { P-Platform.phase port.old ≡ specs.ready }
//@ requires config { P-Platform.pending port.old ≡ ceiling }
//@ requires levels { ceiling ≤ 5 }
//@ ensures greeted { P-Platform.phase port.new ≡ specs.printing }
//@ ensures complete { P-Platform.pending port.new ≡ 0 }
{
    with_console!(port, {
        println!("[kernel] Hello, world!");
        let layout = port.layout();
        if logging::enabled(5, ceiling) {
            println!(
                "\x1b[90m[TRACE] [kernel] .text [{:#x}, {:#x})\x1b[0m",
                layout.text.0, layout.text.1
            );
        }
        if logging::enabled(4, ceiling) {
            println!(
                "\x1b[32m[DEBUG] [kernel] .rodata [{:#x}, {:#x})\x1b[0m",
                layout.rodata.0, layout.rodata.1
            );
        }
        if logging::enabled(3, ceiling) {
            println!(
                "\x1b[34m[ INFO] [kernel] .data [{:#x}, {:#x})\x1b[0m",
                layout.data.0, layout.data.1
            );
        }
        if logging::enabled(2, ceiling) {
            println!(
                "\x1b[93m[ WARN] [kernel] boot_stack top=bottom={:#x}, lower_bound={:#x}\x1b[0m",
                layout.stack.1, layout.stack.0
            );
        }
        if logging::enabled(1, ceiling) {
            println!(
                "\x1b[31m[ERROR] [kernel] .bss [{:#x}, {:#x})\x1b[0m",
                layout.bss.0, layout.bss.1
            );
        }
    });
}
