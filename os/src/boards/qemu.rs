pub const MEMORY_END: usize = 0x8800_0000;

pub const MMIO: &[(usize, usize)] = &[
    (0x0010_0000, 0x00_2000), // VIRT_TEST/RTC  in virt machine
    (0x2000000, 0x10000),
    (VIRT_PLIC, 0x210000),
    (VIRT_UART, 0x9000), // UART and the eight virtio-mmio slots
];

pub type BlockDeviceImpl = crate::drivers::block::VirtIOBlock;
pub type CharDeviceImpl = crate::drivers::chardev::NS16550a<VIRT_UART>;

pub const VIRT_PLIC: usize = 0xC00_0000;
pub const PLIC_NDEV: usize = 95;
pub const VIRT_UART: usize = 0x1000_0000;

const MOUSE_IRQ: usize = 5;
const KEYBOARD_IRQ: usize = 6;
const BLOCK_IRQ: usize = 8;
const UART_IRQ: usize = 10;

// QEMU virt routes virtio-mmio-bus.N to PLIC source N + 1.
const fn virtio_mmio(irq: usize) -> usize {
    0x1000_1000 + (irq - 1) * 0x1000
}

pub const VIRTIO_NET: usize = virtio_mmio(4);
pub const VIRTIO_MOUSE: usize = virtio_mmio(MOUSE_IRQ);
pub const VIRTIO_KEYBOARD: usize = virtio_mmio(KEYBOARD_IRQ);
pub const VIRTIO_GPU: usize = virtio_mmio(7);
pub const VIRTIO_BLOCK: usize = virtio_mmio(BLOCK_IRQ);

#[allow(unused)]
pub const VIRTGPU_XRES: u32 = 1280;
#[allow(unused)]
pub const VIRTGPU_YRES: u32 = 800;

use crate::drivers::block::BLOCK_DEVICE;
use crate::drivers::chardev::{CharDevice, UART};
use crate::drivers::plic::{IntrTargetPriority, PLIC};
use crate::drivers::{KEYBOARD_DEVICE, MOUSE_DEVICE};

pub fn device_init() {
    use riscv::register::sie;
    let mut plic = unsafe { PLIC::new(VIRT_PLIC) };
    let hart_id: usize = 0;
    let supervisor = IntrTargetPriority::Supervisor;
    let machine = IntrTargetPriority::Machine;
    plic.set_threshold(hart_id, supervisor, 0);
    plic.set_threshold(hart_id, machine, 1);
    for intr_src_id in [MOUSE_IRQ, KEYBOARD_IRQ, BLOCK_IRQ, UART_IRQ] {
        plic.enable(hart_id, supervisor, intr_src_id);
        plic.set_priority(intr_src_id, 1);
    }
    unsafe {
        sie::set_sext();
    }
}

pub fn irq_handler() {
    let mut plic = unsafe { PLIC::new(VIRT_PLIC) };
    let intr_src_id = plic.claim(0, IntrTargetPriority::Supervisor);
    match intr_src_id as usize {
        MOUSE_IRQ => MOUSE_DEVICE.handle_irq(),
        KEYBOARD_IRQ => KEYBOARD_DEVICE.handle_irq(),
        BLOCK_IRQ => BLOCK_DEVICE.handle_irq(),
        UART_IRQ => UART.handle_irq(),
        _ => panic!("unsupported IRQ {}", intr_src_id),
    }
    plic.complete(0, IntrTargetPriority::Supervisor, intr_src_id);
}
