#[path = "boards/qemu.rs"]
pub(crate) mod board;

#[macro_use]
pub(crate) mod console;
pub(crate) mod config;
pub(crate) mod device_tree;
pub(crate) mod drivers;
pub(crate) mod fs;
pub(crate) mod lang_items;
pub(crate) mod logging;
pub(crate) mod mm;
pub(crate) mod net;
pub(crate) mod sbi;
pub(crate) mod sync;
pub(crate) mod syscall;
pub(crate) mod task;
pub(crate) mod timer;
pub(crate) mod trap;

pub(crate) mod fifo;
use crate::hal::Platform;
use crate::platform::drivers::chardev::{CharDevice, UART};
use crate::platform::drivers::{GPU_DEVICE, KEYBOARD_DEVICE, MOUSE_DEVICE};
use crate::platform::sync::UPIntrFreeCell;
use lazy_static::lazy_static;
use log::info;

lazy_static! {
    pub static ref DEV_NON_BLOCKING_ACCESS: UPIntrFreeCell<bool> =
        unsafe { UPIntrFreeCell::new(false) };
}

pub struct Rv64 {
    dtb: usize,
    next: u64,
    end: u64,
}

impl Rv64 {
    pub fn at_boot(dtb: usize) -> (Self, u64, u64) {
        unsafe extern "C" {
            safe fn sbss();
            safe fn ebss();
        }
        let next = linker_symbol_addr!(sbss) as u64;
        let end = linker_symbol_addr!(ebss) as u64;
        (Self { dtb, next, end }, next, end)
    }
}

impl Platform for Rv64 {
    fn write(&mut self, address: u64, value: u8) {
        assert!(address == self.next && address < self.end);
        self.next += 1;
        // at_boot starts at sbss. Each store consumes one byte before ebss.
        unsafe { (address as *mut u8).write(value) }
    }

    #[inline(never)]
    fn read_dtb(&mut self) {
        assert_eq!(self.next, self.end);
        // RustSBI may place the DTB below the first page mapped by the kernel.
        device_tree::init(self.dtb);
    }
    fn activate_memory(&mut self) {
        mm::init();
    }
    fn init_uart(&mut self) {
        UART.init();
    }
    fn init_log(&mut self) {
        logging::init();
        info!("CLOCK_FREQ from device tree: {}", device_tree::clock_freq());
    }
    fn init_gpu(&mut self) {
        info!("KERN: init gpu");
        lazy_static::initialize(&GPU_DEVICE);
    }
    fn init_keyboard(&mut self) {
        info!("KERN: init keyboard");
        lazy_static::initialize(&KEYBOARD_DEVICE);
    }
    fn init_mouse(&mut self) {
        info!("KERN: init mouse");
        lazy_static::initialize(&MOUSE_DEVICE);
    }
    fn init_trap(&mut self) {
        info!("KERN: init trap");
        trap::init();
    }
    fn enable_timer(&mut self) {
        trap::enable_timer_interrupt();
    }
    fn arm_timer(&mut self) {
        timer::set_next_trigger();
    }
    fn init_plic(&mut self) {
        board::device_init();
    }
    fn mount(&mut self) {
        fs::list_apps();
    }
    fn create_init(&mut self) {
        task::add_initproc();
    }
    fn enable_async(&mut self) {
        *DEV_NON_BLOCKING_ACCESS.exclusive_access() = true;
    }
}

pub fn start(_board: Rv64) -> ! {
    task::run_tasks();
    panic!("Unreachable in rust_main!");
}
