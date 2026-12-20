//@ #![dialect(Rust)]
//! Kernel log filtering.

/// A ceiling of zero disables all levels from Error (1) to Trace (5).
//@ #[total]
pub fn enabled(level: u8, ceiling: u8) -> bool
//@ ensures { result ≡ leb level ceiling }
{
    level <= ceiling
}
