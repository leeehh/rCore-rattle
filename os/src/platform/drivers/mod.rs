//! Single, permanently mounted legacy VirtIO disk.

mod block;
use alloc::sync::Arc;
pub(crate) use block::dma_base;
use easy_fs::BlockDevice;
use lazy_static::lazy_static;

lazy_static! {
    /// The only owner of the MMIO window and pinned DMA pages.
    pub static ref BLOCK_DEVICE: Arc<dyn BlockDevice> = Arc::new(block::Disk::attach());
}
