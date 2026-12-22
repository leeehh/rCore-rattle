//@ #![dialect(Rust)]
//! Poll the keyboard first. The mouse is sampled only on a keyboard miss.
pub const KEYBOARD: u8 = 1;
pub const MOUSE: u8 = 2;

//@ #[total]
pub fn select(keys: bool, motion: bool) -> u8
//@ ensures keyboard { (result ≡ 1) ↔ (keys ≡ true) }
//@ ensures mouse { (result ≡ 2) ↔ (keys ≡ false × motion ≡ true) }
//@ ensures empty { (result ≡ 0) ↔ (keys ≡ false × motion ≡ false) }
{
    if keys { KEYBOARD } else if motion { MOUSE } else { 0 }
}

/// Preserve the raw 32-bit value, including negative relative deltas.
//@ #[total]
pub fn encode(kind: u16, code: u16, value: u32) -> u64
//@ ensures word { result ≡ specs.input.packed kind code value }
//@ ensures fields { result / 281474976710656 ≡ kind × result / 4294967296 % 65536 ≡ code × result % 4294967296 ≡ value }
{
    (kind as u64) * 0x10000_0000_0000 + (code as u64) * 0x1_0000_0000 + value as u64
}

/// One notification for a nonempty IRQ batch, even if several items arrived.
//@ #[total]
pub fn notify(count: u64) -> bool
//@ ensures signal { (result ≡ true) ↔ (0 < count) }
{
    count != 0
}

//@ #[total]
pub fn key_pressed(uart_empty: bool) -> u8
//@ ensures uart { result ≡ cond uart_empty 0 1 }
{
    if uart_empty { 0 } else { 1 }
}
