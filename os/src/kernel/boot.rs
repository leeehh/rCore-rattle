//@ #![dialect(Rust)]
//! Boot from linker-supplied bounds and a platform-selected log threshold.

use super::{bss, logging};
use crate::hal::Platform;

/// Initialize the kernel and install the trap vector before reading the linker table.
//@ #[total]
pub fn run<P: Platform>(port: &mut P, start: u64, end: u64, ceiling: u8) -> u64
//@ requires bounds { start ≤ end }
//@ requires position { P-Platform.next port.old ≡ start }
//@ requires region { P-Platform.limit port.old ≡ end }
//@ requires fresh { P-Platform.phase port.old ≡ specs.cold }
//@ requires config { P-Platform.pending port.old ≡ ceiling }
//@ requires levels { ceiling ≤ 5 }
//@ ensures initialized { P-Platform.phase port.new ≡ specs.images_ready }
//@ ensures initial { 1 ≤ result × result ≤ 64 }
//@ ensures direct { bit_and (P-Platform.vector port.new) 3 ≡ 0 }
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

    port.init_heap();
    port.activate_kernel();
    port.init_trap();
    port.image_count()
}

/// Each image gets one TCB and kernel stack, in the order of the linker table.
//@ #[total]
pub fn prepare<I: crate::hal::Images>(images: &mut I, total: u64)
//@ requires count { 1 ≤ total × total ≤ 64 × I-Images.total images.old ≡ total }
//@ requires empty { I-Images.count images.old ≡ 0 × I-Images.synced images.old ≡ false }
//@ ensures ready { I-Images.count images.new ≡ total × I-Images.synced images.new ≡ true }
{
    let mut index = 0u64;
    while index < total {
        images.install(index);
        index += 1;
    }
    images.sync();
}
