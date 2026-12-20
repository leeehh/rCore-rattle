//! Panic output bypasses the log filter and requests a failing QEMU exit.

use core::panic::PanicInfo;

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    match info.location() {
        Some(at) => println!(
            "[kernel] Panicked at {}:{} {}",
            at.file(),
            at.line(),
            info.message()
        ),
        None => println!("[kernel] Panicked: {}", info.message()),
    }
    crate::board::exit(crate::shared::exit::FAILURE)
}
