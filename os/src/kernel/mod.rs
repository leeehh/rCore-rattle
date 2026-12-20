//@ #![dialect(Rust)]
//! Production kernel control flow, compiled both for RV64 and for verification.

#[macro_use]
mod console;

pub mod boot;
pub mod bss;
pub mod exit;
pub mod logging;
pub mod panic;
