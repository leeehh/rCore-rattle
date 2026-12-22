#![allow(dead_code)]
mod block_tests;
mod device_tests;
mod dma_tests;
#[path = "../os/src/hal/mod.rs"]
mod hal;
#[path = "../os/src/kernel/mod.rs"]
mod kernel;
mod net_tests;
mod storage_tests;
mod sync_tests;
mod syscall_tests;
mod timer_tests;
mod trap_tests;
#[path = "../easy-fs/src/verified/mod.rs"]
mod verified;
mod walk_tests;
