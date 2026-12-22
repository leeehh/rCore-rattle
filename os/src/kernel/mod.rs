//@ #![dialect(Rust)]
//! Production kernel control flow, compiled both for RV64 and for verification.

#[macro_use]
mod console;

pub mod argv;
pub mod block;
pub mod boot;
pub mod bss;
pub mod context;
pub mod fs;
pub mod logging;
pub mod mm;
pub mod panic;
pub mod process;
pub mod record;
pub mod syscall;
pub mod task;
pub mod sync;
pub mod deadlock;
pub mod timer;
pub mod trap;
