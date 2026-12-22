//@ #![dialect(Rust)]
//! RV64 trap policy, including S-mode interrupts during a system call.

use crate::hal::trap::Interrupts;

pub const UNSUPPORTED: u8 = 0;
pub const ECALL: u8 = 1;
pub const FAULT: u8 = 2;
pub const ILLEGAL: u8 = 3;
pub const TIMER: u8 = 4;
pub const EXTERNAL: u8 = 5;

/// An S-mode exception is fatal. Only user exceptions become signals.
//@ #[total]
pub fn classify(cause: u64, supervisor: bool) -> u8
//@ ensures choice { result ≡ specs.trap.action cause supervisor }
{
    if cause == 0x8000_0000_0000_0005 {
        TIMER
    } else if cause == 0x8000_0000_0000_0009 {
        EXTERNAL
    } else if supervisor {
        UNSUPPORTED
    } else {
        match cause {
            8 => ECALL,
            1 | 5 | 7 | 12 | 13 | 15 => FAULT,
            2 => ILLEGAL,
            _ => UNSUPPORTED,
        }
    }
}

/// Kernel ticks deliver wakeups, then resume the interrupted kernel stack.
//@ #[total]
pub fn dispatch<P: Interrupts>(port: &mut P, cause: u64, supervisor: bool) -> u8
//@ requires initial { P-Interrupts.stage port.old ≡ 0 }
//@ ensures selected { result ≡ specs.trap.action cause supervisor }
//@ ensures effect { P-Interrupts.stage port.new ≡ specs.trap.effect cause supervisor }
//@ ensures kernel { supervisor ≡ true → P-Interrupts.stage port.new ≢ 3 }
{
    let action = classify(cause, supervisor);
    if action == TIMER {
        port.rearm();
        port.wake_expired();
        if !supervisor {
            port.preempt();
        }
    } else if action == EXTERNAL {
        port.external();
    }
    action
}

/// RV64 ECALL instructions occupy four bytes, even with compressed instructions.
//@ #[total]
pub fn resume_pc(pc: u64) -> u64
//@ requires room { pc + 4 < 2 ^ 64 }
//@ ensures next { result ≡ pc + 4 }
{
    pc + 4
}

pub struct Mask {
    pub depth: u64,
    pub saved: bool,
}

/// The CSR is already masked on entry. Remember only the outermost SIE.
//@ #[total]
pub fn enter(m: &mut Mask, sie: bool)
//@ requires room { m.old.depth + 1 < 2 ^ 64 }
//@ ensures nested { m.new.depth ≡ m.old.depth + 1 }
//@ ensures remembered { m.new.saved ≡ specs.trap.save m.old.depth m.old.saved sie }
{
    if m.depth == 0 {
        m.saved = sie;
    }
    m.depth += 1;
}

/// Tell the platform to re-enable interrupts only on the matching outer exit.
//@ #[total]
pub fn leave(m: &mut Mask) -> bool
//@ requires active { 0 < m.old.depth }
//@ ensures released { m.new.depth + 1 ≡ m.old.depth × m.new.saved ≡ m.old.saved }
//@ ensures enable { result ≡ specs.trap.restore m.old.depth m.old.saved }
{
    m.depth -= 1;
    m.depth == 0 && m.saved
}
