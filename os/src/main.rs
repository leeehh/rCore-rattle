#![no_std]
#![no_main]

macro_rules! linker_symbol_addr {
    ($symbol:path) => {
        ($symbol as *const ()).addr()
    };
}

extern crate alloc;

#[macro_use]
extern crate bitflags;

mod hal;
mod kernel;
mod platform;

core::arch::global_asm!(include_str!("entry.asm"));

#[unsafe(no_mangle)]
pub fn rust_main(_hart_id: usize, dtb_pa: usize) -> ! {
    let (mut port, start, end) = platform::Rv64::at_boot(dtb_pa);
    kernel::boot::run(&mut port, start, end);
    platform::start(port)
}
