//@ #![dialect(Rust)]
//! Filesystem policies shared by RV64 and the verification target.
pub mod fd;
pub mod inode;
pub mod open;
#[allow(dead_code)] // The chapter 8 fstat entry always returns -1.
pub mod stat;
pub mod stdio;
pub mod pipe;
