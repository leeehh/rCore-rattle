//@ #![dialect(Rust)]
//! Values written to the QEMU virt test device.

/// Report a successful shutdown.
pub const SUCCESS: u32 = 0x5555;
/// Report an unsuccessful shutdown with status 1.
pub const FAILURE: u32 = 0x1_3333;
/// Request a reset.
pub const RESET: u32 = 0x7777;

/// Pack the low half of a status above the 16-bit failure tag.
//@ #[total]
pub fn encode(code: u32) -> u32
//@ ensures low { result % (2 ^ 16) ≡ 0x3333 }
//@ ensures high { result / (2 ^ 16) ≡ code % (2 ^ 16) }
{
    (code << 16) | 0x3333
}

/// Preserve the three board commands and encode all other values as statuses.
//@ #[total]
pub fn exit_word(code: u32) -> u32
//@ ensures {
//@     result ≡ cond (eqb code 0x5555 || eqb code 0x1_3333 || eqb code 0x7777)
//@                   code ((code % (2 ^ 16)) * (2 ^ 16) + 0x3333)
//@ }
{
    match code {
        SUCCESS | FAILURE | RESET => code,
        _ => encode(code),
    }
}
