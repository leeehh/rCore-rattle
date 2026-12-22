//! Memory management implementation
//!
//! SV39 page-based virtual-memory architecture for RV64 systems, and
//! everything about memory management, like frame allocator, page table,
//! map area and memory set, is implemented here.
//!
//! Every task or process has a memory_set to control its virtual memory.

mod address;
mod frame_allocator;
mod heap_allocator;
mod memory_set;
mod page_table;

use address::VPNRange;
pub use address::{PhysAddr, PhysPageNum, VirtAddr, VirtPageNum};
pub use frame_allocator::{frame_alloc, FrameTracker};
pub use memory_set::remap_test;
pub use memory_set::{kernel_stack_position, MapPermission, MemorySet, KERNEL_SPACE};
pub use page_table::{PTEFlags, PageTable, PageTableEntry};

/// Initialize allocation before constructing the kernel page table.
pub fn init_allocators() {
    heap_allocator::init_heap();
    frame_allocator::init_frame_allocator();
}

/// Activate the initial identity mapping and trampoline.
pub fn activate_kernel() {
    KERNEL_SPACE.exclusive_access().activate();
}
