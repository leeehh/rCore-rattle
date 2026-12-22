//@ #![dialect(Rust)]
//! Filesystem policies shared by RV64 and the verification target.
pub mod fd;
pub mod inode;
pub mod open;
pub mod stat;
pub mod stdio;
pub mod pipe;
