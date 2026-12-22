//@ #![dialect(Rust)]
use crate::hal::Platform;
use super::bss;

/// Only enter asynchronous I/O after loading initproc from the synchronous disk.
//@ #[total]
pub fn run<P: Platform>(port: &mut P, start: u64, end: u64)
//@ requires fresh { P-Platform.phase port.old ≡ specs.cold }
//@ requires bounds { start ≤ end × P-Platform.next port.old ≡ start × P-Platform.limit port.old ≡ end }
//@ ensures initialized { P-Platform.phase port.new ≡ specs.runnable }
{
    bss::clear(port, start, end);
    port.read_dtb();
    port.activate_memory();
    port.init_uart();
    port.init_log();
    port.init_gpu();
    port.init_keyboard();
    port.init_mouse();
    port.init_trap();
    port.enable_timer();
    port.arm_timer();
    port.init_plic();
    port.mount();
    port.create_init();
    port.enable_async();
}
