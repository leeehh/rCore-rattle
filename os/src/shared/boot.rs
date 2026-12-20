//@ #![dialect(Rust)]
//! The platform executes these actions in order, then sends the exit status.

use super::exit::SUCCESS;

/// One step on the normal boot path.
pub enum Action {
    ClearBss,
    InitLog,
    Greet,
    Text,
    Rodata,
    Data,
    Stack,
    Bss,
}

/// Each entry denotes one action. Logging can suppress output, never the greeting.
//@ #[total]
pub fn plan() -> ([Action; 8], u32)
//@ ensures order { result.0 ≡ specs.order }
//@ ensures status { result.1 ≡ 0x5555 }
{
    use Action::*;
    (
        [ClearBss, InitLog, Greet, Text, Rodata, Data, Stack, Bss],
        SUCCESS,
    )
}

/// Log levels run from 1 (error) to 5 (trace). A ceiling of 0 disables all five.
//@ #[total]
pub fn enabled(level: u8, ceiling: u8) -> bool
//@ ensures { result ≡ leb level ceiling }
{
    level <= ceiling
}
