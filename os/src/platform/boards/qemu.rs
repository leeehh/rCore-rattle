pub const MEMORY_END: usize = 0x8800_0000;

pub const MMIO: &[(usize, usize)] = &[
    (0x0010_0000, 0x00_2000), // VIRT_TEST/RTC  in virt machine
    (0x2000000, 0x10000),
    (VIRT_PLIC, 0x210000),
    (VIRT_UART, 0x9000), // UART and the eight virtio-mmio slots
];

pub type BlockDeviceImpl = crate::platform::drivers::block::VirtIOBlock;
pub type CharDeviceImpl = crate::platform::drivers::chardev::NS16550a<VIRT_UART>;

pub const VIRT_PLIC: usize = 0xC00_0000;
pub const VIRT_UART: usize = 0x1000_0000;

use crate::kernel::interrupt;

#[allow(unused)]
pub const VIRTGPU_XRES: u32 = 1280;
#[allow(unused)]
pub const VIRTGPU_YRES: u32 = 800;

use crate::platform::drivers::block::BLOCK_DEVICE;
use crate::platform::drivers::chardev::{CharDevice, UART};
use crate::platform::drivers::plic::{IntrTargetPriority, PLIC};
use crate::platform::drivers::{KEYBOARD_DEVICE, MOUSE_DEVICE};

pub fn device_init() {
    let mut plic = unsafe { PLIC::new(VIRT_PLIC) };
    interrupt::configure(&mut plic);
}

impl crate::hal::interrupt::Setup for PLIC {
    fn thresholds(&mut self, supervisor: u32, machine: u32) {
        self.set_threshold(0, IntrTargetPriority::Supervisor, supervisor);
        self.set_threshold(0, IntrTargetPriority::Machine, machine);
    }
    fn arm(&mut self, id: u32, priority: u32) {
        self.enable(0, IntrTargetPriority::Supervisor, id as usize);
        self.set_priority(id as usize, priority);
    }
    fn unmask(&mut self) {
        unsafe { riscv::register::sie::set_sext() }
    }
}

impl crate::hal::interrupt::Controller for PLIC {
    fn claim(&mut self) -> u32 {
        self.claim(0, IntrTargetPriority::Supervisor)
    }

    fn dispatch(&mut self, device: u8) {
        match device {
            interrupt::MOUSE => MOUSE_DEVICE.handle_irq(),
            interrupt::KEYBOARD => KEYBOARD_DEVICE.handle_irq(),
            interrupt::BLOCK => BLOCK_DEVICE.handle_irq(),
            interrupt::UART => UART.handle_irq(),
            _ => unreachable!(),
        }
    }

    fn complete(&mut self, id: u32) {
        self.complete(0, IntrTargetPriority::Supervisor, id);
    }
}

pub fn irq_handler() {
    let mut plic = unsafe { PLIC::new(VIRT_PLIC) };
    let (known, source) = interrupt::service(&mut plic);
    if !known {
        panic!("unsupported IRQ {}", source);
    }
}
