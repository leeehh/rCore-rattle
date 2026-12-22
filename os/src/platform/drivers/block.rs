//! Legacy queue 0 on the QEMU virt machine. The reference transport accepts
//! arbitrary slices but translates only their first byte. Use an explicit
//! single-chain queue and a private, physically contiguous staging page.
use crate::hal::block::Queue;
use crate::kernel::block;
use crate::platform::sync::UPSafeCell;
use core::arch::asm;
use core::ptr::{copy_nonoverlapping, read_volatile, write_volatile};
use easy_fs::BlockDevice;
use virtio_drivers::{DeviceType, VirtIOHeader};

// Never put these frames on the allocator free list. They belong to the BSS
// of the resident kernel and are identity-mapped under its Sv39 root.
#[repr(C, align(4096))]
struct Arena([u8; 3 * 4096]);

#[no_mangle]
static mut VIRTIO_ARENA: Arena = Arena([0; 3 * 4096]);

pub(crate) fn dma_base() -> usize {
    (&raw mut VIRTIO_ARENA) as usize
}

struct Controller {
    mmio: &'static mut VirtIOHeader,
    capacity: u64,
    cursor: u16,
    stage: u8,
}

pub(super) struct Disk(UPSafeCell<Controller>);

impl Disk {
    pub(super) fn attach() -> Self {
        let base = dma_base();
        assert!(block::valid_arena(base as u64));
        // SAFETY: the unique global device is attached once after the
        // supervisor mappings have been checked. The BSS starts at zero.
        unsafe {
            let mmio = &mut *(block::MMIO as *mut VirtIOHeader);
            assert!(mmio.verify() && matches!(mmio.device_type(), DeviceType::Block));
            mmio.begin_init(|_| 0);
            let cfg = mmio.config_space() as *const u32;
            let capacity = read_volatile(cfg) as u64 | ((read_volatile(cfg.add(1)) as u64) << 32);
            assert!(capacity != 0 && !mmio.queue_used(0) && mmio.max_queue_size() >= 16);
            // Poll used.idx and request no external IRQ (VRING_AVAIL_F_NO_INTERRUPT).
            write_volatile((base + 256) as *mut u16, 1);
            asm!("fence iorw, iorw", options(nostack));
            mmio.queue_set(0, 16, 4096, (base / 4096) as u32);
            mmio.finish_init();
            Self(UPSafeCell::new(Controller {
                mmio,
                capacity,
                cursor: 0,
                stage: 0,
            }))
        }
    }
}

/// The exclusive controller borrow and the file buffer live until completion.
struct Io<'a> {
    controller: &'a mut Controller,
    source: &'a [u8],
    target: &'a mut [u8],
}

impl BlockDevice for Disk {
    fn read_block(&self, block_id: usize, buf: &mut [u8]) {
        let len = buf.len() as u64;
        let mut io = Io {
            controller: &mut self.0.exclusive_access(),
            source: &[],
            target: buf,
        };
        assert!(block::transfer(&mut io, block_id as u64, len, false));
    }

    fn write_block(&self, block_id: usize, buf: &[u8]) {
        let mut io = Io {
            controller: &mut self.0.exclusive_access(),
            source: buf,
            target: &mut [],
        };
        assert!(block::transfer(
            &mut io,
            block_id as u64,
            buf.len() as u64,
            true
        ));
    }
}

// Named boundaries also allow a debugger to inspect the DMA ring before
// notifying the device and after observing completion.
#[inline(never)]
#[no_mangle]
fn virtio_submit(mmio: &mut VirtIOHeader) {
    unsafe { asm!("fence iorw, iorw", options(nostack)) };
    mmio.notify(0);
}

#[inline(never)]
#[no_mangle]
fn virtio_complete() {
    unsafe { asm!("fence iorw, iorw", options(nostack)) };
}

impl Queue for Io<'_> {
    fn inspect(&self) -> (u64, bool) {
        (self.controller.capacity, self.controller.stage == 0)
    }

    fn submit(&mut self, sector: u64, writing: bool, flags: u16) {
        let base = dma_base();
        let (header, status, payload) = block::buffers(base as u64);
        let (slot, ticket) = block::advance(self.controller.cursor);
        self.controller.stage = 1;
        // SAFETY: transfer checked the sector, direction and length. No
        // descriptor is in flight. Header fields are little-endian on RV64.
        unsafe {
            write_volatile(header as *mut u64, writing as u64);
            write_volatile((header + 8) as *mut u64, sector);
            write_volatile(status as *mut u8, 0xff);
            if writing {
                copy_nonoverlapping(self.source.as_ptr(), payload as *mut u8, 512);
            }
            for i in 0..3u8 {
                let (addr, len, access, next) = block::descriptor(base as u64, i, flags);
                let desc = base + i as usize * 16;
                write_volatile(desc as *mut u64, addr);
                write_volatile((desc + 8) as *mut u32, len);
                write_volatile((desc + 12) as *mut u16, access);
                write_volatile((desc + 14) as *mut u16, next);
            }
            // The head of our sole descriptor chain is always slot zero.
            write_volatile((base + 260 + 2 * slot as usize) as *mut u16, 0);
            asm!("fence w,w", options(nostack));
            write_volatile((base + 258) as *mut u16, ticket);
        }
        virtio_submit(self.controller.mmio);
    }

    fn wait(&mut self) {
        let base = dma_base();
        let cursor = self.controller.cursor;
        let (slot, ticket) = block::advance(cursor);
        let (_, status, _) = block::buffers(base as u64);
        // SAFETY: only the device writes used.idx and the completion record.
        // The acquire fence orders the status and payload reads after used.idx.
        unsafe {
            let used = (base + 4098) as *const u16;
            let observed = loop {
                let observed = read_volatile(used);
                if observed != cursor {
                    break observed;
                }
                core::hint::spin_loop();
            };
            virtio_complete();
            let head = read_volatile((base + 4100 + 8 * slot as usize) as *const u32);
            assert!(
                block::completed(cursor, observed, head, read_volatile(status as *const u8)),
                "VirtIO block request failed"
            );
        }
        self.controller.cursor = ticket;
        self.controller.stage = 2;
    }

    fn consume(&mut self) {
        assert_eq!(self.controller.stage, 2);
        if !self.target.is_empty() {
            let (_, _, payload) = block::buffers(dma_base() as u64);
            // SAFETY: the validated 512-byte destination cannot alias the
            // private DMA pages. Completion has transferred ownership back.
            unsafe { copy_nonoverlapping(payload as *const u8, self.target.as_mut_ptr(), 512) };
        }
        self.controller.stage = 0;
    }
}
