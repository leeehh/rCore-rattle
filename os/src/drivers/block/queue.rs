//! Legacy VirtIO block transport. The dependency's nonblocking methods
//! borrow a temporary request header. Store one header per pending chain
//! in the controller's DMA allocation, valid through the used-ring pop.
use crate::drivers::bus::virtio::VirtioHal;
use core::sync::atomic::{Ordering, fence};
use virtio_drivers::{BlkResp, Hal, RespStatus, VirtIOHeader};

pub struct Controller {
    header: &'static mut VirtIOHeader,
    base: usize,
    available: u16,
    used: u16,
    occupied: [bool; 5],
}

impl Controller {
    pub fn new(header: &'static mut VirtIOHeader) -> Self {
        assert!(header.verify());
        header.begin_init(|_| 0);
        assert!(!header.queue_used(0) && header.max_queue_size() >= 16);
        // FrameTracker zeroes both pages before the device sees them.
        let base = VirtioHal::dma_alloc(2);
        header.queue_set(0, 16, 4096, (base >> 12) as u32);
        header.finish_init();
        Self {
            header,
            base,
            available: 0,
            used: 0,
            occupied: [false; 5],
        }
    }

    pub fn virt_queue_size(&self) -> u16 {
        16
    }

    // SAFETY: the caller must pin the buffer and status byte until the
    // corresponding used entry is observed, without overlapping CPU access.
    unsafe fn submit(
        &mut self,
        sector: usize,
        payload: usize,
        status: &mut BlkResp,
        out: bool,
    ) -> u16 {
        let slot = self
            .occupied
            .iter()
            .position(|busy| !busy)
            .expect("VirtIO block queue full");
        self.occupied[slot] = true;
        let (token, offset) = chain(slot as u16);
        let request = self.base + offset as usize;
        let data = VirtioHal::virt_to_phys(payload);
        let response = VirtioHal::virt_to_phys(status as *mut BlkResp as usize);
        let (index, next) = advance(self.available);
        unsafe {
            (request as *mut u64).write_volatile(out as u64);
            ((request + 8) as *mut u64).write_volatile(sector as u64);
            for i in 0..3 {
                let (addr, len, flags, link) =
                    descriptor(token, i, request as u64, data as u64, response as u64, out);
                let ptr = self.base + (token + i) as usize * 16;
                (ptr as *mut u64).write_volatile(addr);
                ((ptr + 8) as *mut u32).write_volatile(len);
                ((ptr + 12) as *mut u16).write_volatile(flags);
                ((ptr + 14) as *mut u16).write_volatile(link);
            }
            ((self.base + 260 + 2 * index as usize) as *mut u16).write_volatile(token);
            fence(Ordering::SeqCst);
            ((self.base + 258) as *mut u16).write_volatile(next);
        }
        self.available = next;
        fence(Ordering::SeqCst);
        self.header.notify(0);
        token
    }

    pub unsafe fn read_block_nb(
        &mut self,
        sector: usize,
        buf: &mut [u8],
        status: &mut BlkResp,
    ) -> u16 {
        assert_eq!(buf.len(), 512);
        unsafe { self.submit(sector, buf.as_mut_ptr() as usize, status, false) }
    }

    pub unsafe fn write_block_nb(
        &mut self,
        sector: usize,
        buf: &[u8],
        status: &mut BlkResp,
    ) -> u16 {
        assert_eq!(buf.len(), 512);
        unsafe { self.submit(sector, buf.as_ptr() as usize, status, true) }
    }

    pub fn pop_used(&mut self) -> Option<u16> {
        let count = unsafe { ((self.base + 4098) as *const u16).read_volatile() };
        if self.used == count {
            return None;
        }
        fence(Ordering::SeqCst);
        let (index, next) = advance(self.used);
        let token =
            unsafe { ((self.base + 4100 + 8 * index as usize) as *const u32).read_volatile() };
        let slot = slot(token);
        assert!(slot.0 && self.occupied[slot.1 as usize]);
        self.occupied[slot.1 as usize] = false;
        self.used = next;
        Some(token as u16)
    }

    pub fn ack(&mut self) {
        self.header.ack_interrupt();
    }

    pub fn wait(&mut self, token: u16) {
        loop {
            if let Some(done) = self.pop_used() {
                assert_eq!(done, token);
                return;
            }
            core::hint::spin_loop();
        }
    }

    pub fn successful(response: &BlkResp) -> bool {
        unsafe { core::ptr::read_volatile(response).status() == RespStatus::Ok }
    }
}

/// Five independent three-descriptor chains fit in the 16-entry queue.
/// Headers reside after the avail ring in the first of two pinned pages.
fn chain(slot: u16) -> (u16, u16) {
    (slot * 3, 512 + slot * 16)
}

fn slot(token: u32) -> (bool, u32) {
    (token < 15 && token % 3 == 0, token / 3)
}

fn advance(cursor: u16) -> (u16, u16) {
    (cursor % 16, if cursor == 65535 { 0 } else { cursor + 1 })
}

fn descriptor(
    token: u16,
    i: u16,
    header: u64,
    buf: u64,
    status: u64,
    out: bool,
) -> (u64, u32, u16, u16) {
    if i == 0 {
        (header, 16, 1, token + 1)
    } else if i == 1 {
        (buf, 512, if out { 1 } else { 3 }, token + 2)
    } else {
        (status, 1, 2, 0)
    }
}
