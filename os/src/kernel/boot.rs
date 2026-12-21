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
//@ ensures initial { 1 ≤ result × result ≤ 16 }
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
    port.init_trap();
    port.image_count()
}

/// All code is resident and visible before the timer is armed and task 0
/// becomes current. No Rust borrow of the loader survives the switch.
//@ #[total]
pub fn start<I: crate::hal::loader::Images, T: crate::hal::timer::Clock>(
    images: &mut I,
    clock: &mut T,
    total: u64,
) -> super::task::Scheduler
//@ requires number { 1 ≤ total × total ≤ 16 × I-Images.total images.old ≡ total }
//@ requires fresh { I-Images.count images.old ≡ 0 × I-Images.synced images.old ≡ false }
//@ requires masked { T-Clock.enabled clock.old ≡ false }
//@ ensures loaded { I-Images.count images.new ≡ total × I-Images.synced images.new ≡ true }
//@ ensures memory {
//@     I-Images.byte images.new ≡ specs.installed 0x80400000 (specs.slot total)
//@         (I-Images.watch images.old) (I-Images.target images.old) (I-Images.byte images.old)
//@ }
//@ ensures view { I-Images.watch images.new ≡ I-Images.watch images.old }
//@ ensures armed { T-Clock.enabled clock.new ≡ true × T-Clock.armed clock.new ≡ true × T-Clock.pending clock.new ≡ false }
//@ ensures alarm { T-Clock.deadline clock.new ≡ specs.next_deadline (T-Clock.ticks clock.old) (T-Clock.period clock.old) }
//@ ensures initial { specs.scheduler.SchedInitial result × result.total ≡ total }
{
    super::loader::load_all(images, total);
    super::timer::init(clock);
    super::task::Scheduler::new(total)
}
