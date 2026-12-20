//@ #![dialect(Rust)]
//! The kernel selects which requests the board must format and send.

use crate::hal::{Platform, Section};

/// A ceiling of zero disables all levels from Error (1) to Trace (5).
//@ #[total]
pub fn enabled(level: u8, ceiling: u8) -> bool
//@ ensures { result ≡ leb level ceiling }
{
    level <= ceiling
}

/// Each call consumes one candidate in descending priority-number order.
//@ #[total]
pub fn emit<P: Platform>(port: &mut P, section: Section, level: u8, ceiling: u8)
//@ requires greeted { P-Platform.phase port.old ≡ specs.printing }
//@ requires section { specs.level section ≡ level }
//@ requires positive { 0 < level }
//@ requires before { P-Platform.pending port.old ≡ min level ceiling }
//@ ensures greeted { P-Platform.phase port.new ≡ specs.printing }
//@ ensures after { P-Platform.pending port.new ≡ min (level - 1) ceiling }
{
    if enabled(level, ceiling) {
        port.log(section);
    }
}
