use crate::kernel::dma;
use crate::platform::mm::{
    FrameTracker, PageTable, PhysAddr, PhysPageNum, VirtAddr, frame_alloc_more, kernel_token,
};
use crate::platform::sync::UPIntrFreeCell;
use alloc::vec::Vec;
use lazy_static::*;
use virtio_drivers::Hal;

lazy_static! {
    static ref QUEUE_FRAMES: UPIntrFreeCell<Vec<Vec<FrameTracker>>> =
        unsafe { UPIntrFreeCell::new(Vec::new()) };
}

pub struct VirtioHal;

impl Hal for VirtioHal {
    fn dma_alloc(pages: usize) -> usize {
        let frames = frame_alloc_more(pages).unwrap();
        let base = frames.last().unwrap().ppn;
        QUEUE_FRAMES.exclusive_access().push(frames);
        dma::physical(base.0 as u64) as usize
    }

    fn dma_dealloc(pa: usize, pages: usize) -> i32 {
        let base: PhysPageNum = PhysAddr::from(pa).into();
        // Drop the owners exactly once, after the device releases this run.
        let frames = QUEUE_FRAMES.exclusive_session(|runs| {
            let index = runs
                .iter()
                .position(|run| run.len() == pages && run.last().unwrap().ppn == base)
                .expect("unknown VirtIO DMA allocation");
            runs.swap_remove(index)
        });
        for (i, frame) in frames.into_iter().rev().enumerate() {
            assert_eq!(
                frame.ppn.0,
                dma::release_page(base.0 as u64, i as u64) as usize
            );
            drop(frame);
        }
        0
    }

    fn phys_to_virt(addr: usize) -> usize {
        addr
    }

    fn virt_to_phys(vaddr: usize) -> usize {
        PageTable::from_token(kernel_token())
            .translate_va(VirtAddr::from(vaddr))
            .unwrap()
            .0
    }
}
