//@ #![dialect(Rust)]
//! Boot from linker-supplied bounds and a platform-selected log threshold.

use super::{bss, exit, logging};
use crate::hal::Platform;

/// Initialize the kernel, print the boot log and request a successful exit.
//@ #[total]
pub fn run<P: Platform>(port: &mut P, start: u64, end: u64, ceiling: u8) -> crate::Exit
//@ requires bounds { start ≤ end }
//@ requires position { P-Platform.next port.old ≡ start }
//@ requires region { P-Platform.limit port.old ≡ end }
//@ requires fresh { P-Platform.phase port.old ≡ specs.cold }
//@ requires config { P-Platform.pending port.old ≡ ceiling }
//@ requires levels { ceiling ≤ 5 }
//@ ensures sent { P-Platform.phase port.new ≡ specs.sent }
//@ ensures success { P-Platform.status port.new ≡ 0x5555 }
{
    bss::clear(port, start, end);
    port.init_log(ceiling);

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
        // The stack is printed top first.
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

    port.request_exit(exit::exit_word(exit::SUCCESS))
}
