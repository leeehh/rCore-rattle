//@ #![dialect(Rust)]
//! Single source of truth for supervisor IRQs, device selection and completion.
use crate::hal::interrupt::{Controller, Setup};

pub const MOUSE_IRQ: u32 = 5;
pub const KEYBOARD_IRQ: u32 = 6;
pub const BLOCK_IRQ: u32 = 8;
pub const UART_IRQ: u32 = 10;
pub const MOUSE: u8 = 1;
pub const KEYBOARD: u8 = 2;
pub const BLOCK: u8 = 3;
pub const UART: u8 = 4;

//@ #[total]
pub fn route(source: u32) -> u8
//@ ensures selected { result ≡ specs.interrupt.route source }
//@ ensures valid { result ≤ 4 }
{
    match source {
        MOUSE_IRQ => MOUSE,
        KEYBOARD_IRQ => KEYBOARD,
        BLOCK_IRQ => BLOCK,
        UART_IRQ => UART,
        _ => 0,
    }
}

/// A rejected source is reported to the board's panic path without a completion.
//@ #[total]
pub fn service<C: Controller>(p: &mut C) -> (bool, u32)
//@ requires idle { C-Controller.stage p.old ≡ 0 }
//@ ensures source { result.1 ≡ C-Controller.source p.old }
//@ ensures supported { (result.0 ≡ true) ↔ (0 < specs.interrupt.route result.1) }
//@ ensures complete { result.0 ≡ true → C-Controller.stage p.new ≡ 3 × C-Controller.ack p.new ≡ result.1 }
//@ ensures delivered { result.0 ≡ true → C-Controller.device p.new ≡ specs.interrupt.route result.1 }
//@ ensures unknown { result.0 ≡ false → C-Controller.stage p.new ≡ 1 × C-Controller.ack p.new ≡ C-Controller.ack p.old }
{
    let id = p.claim();
    let target = route(id);
    if target == 0 {
        return (false, id);
    }
    p.dispatch(target);
    p.complete(id);
    (true, id)
}

/// VirtIO MMIO slot n is connected to PLIC source n + 1.
//@ #[total]
pub fn mmio(irq: u32) -> u64
//@ requires virt { 1 ≤ irq × irq ≤ 8 }
//@ ensures address { result ≡ 0x10000000 + irq * 4096 }
//@ ensures page { result % 4096 ≡ 0 × 0x10001000 ≤ result × result < 0x10009000 }
{
    0x1000_1000 + ((irq - 1) as u64) * 4096
}

/// Offset of a priority register, and enable word and bit for hart 0 S-mode.
//@ #[total]
pub fn registers(source: u64) -> (bool, u64, u64, u64)
//@ ensures valid { (result.0 ≡ true) ↔ (0 < source × source ≤ 95) }
//@ ensures priority { result.0 ≡ true → result.1 ≡ 4 * source × result.1 < 0x1000 }
//@ ensures enable { result.0 ≡ true → result.2 ≡ 0x2080 + 4 * (source / 32) × result.3 ≡ source % 32 × result.3 < 32 }
{
    if source == 0 || source > 95 {
        return (false, 0, 0, 0);
    }
    (true, 4 * source, 0x2080 + (source / 32) * 4, source % 32)
}


/// PLIC delivers a pending source only when its priority exceeds the threshold.
//@ #[total]
pub fn configure<C: Setup>(p: &mut C)
//@ ensures external { C-Setup.external p.new ≡ true }
//@ ensures inputs { C-Setup.active p.new 5 ≡ true × C-Setup.active p.new 6 ≡ true }
//@ ensures storage_uart { C-Setup.active p.new 8 ≡ true × C-Setup.active p.new 10 ≡ true }
{
    p.thresholds(0, 1);
    p.arm(MOUSE_IRQ, 1);
    p.arm(KEYBOARD_IRQ, 1);
    p.arm(BLOCK_IRQ, 1);
    p.arm(UART_IRQ, 1);
    p.unmask();
}
