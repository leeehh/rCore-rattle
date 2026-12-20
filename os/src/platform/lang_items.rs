//! Panic output bypasses the logger, including failures during early boot.

use super::Rv64;
use core::panic::PanicInfo;

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    // A panic may happen during clearing. Never take the BSS a second time.
    let mut port = Rv64 {
        unwritten: 0..0,
        panic: Some(info),
    };
    crate::kernel::panic::fail(&mut port);
    super::wait()
}

pub(super) fn report(info: &PanicInfo<'_>) {
    match info.location() {
        Some(at) => println!(
            "[kernel] Panicked at {}:{} {}",
            at.file(),
            at.line(),
            info.message()
        ),
        None => println!("[kernel] Panicked: {}", info.message()),
    }
}
