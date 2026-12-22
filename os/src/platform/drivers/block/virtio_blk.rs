use super::BlockDevice;
use super::queue::Controller;
use crate::platform::DEV_NON_BLOCKING_ACCESS;
use crate::hal::block::{Request, Used};
use crate::kernel::block;
use crate::kernel::interrupt;
use crate::platform::sync::{Condvar, UPIntrFreeCell, UPIntrRefMut};
use crate::platform::task::{TaskContext, schedule};
use alloc::collections::BTreeMap;
use virtio_drivers::{BlkResp, VirtIOHeader};

pub struct VirtIOBlock {
    virtio_blk: UPIntrFreeCell<Controller>,
    condvars: BTreeMap<u16, Condvar>,
}

enum Buffer<'a> {
    Read(&'a mut [u8]),
    Write(&'a [u8]),
}

struct Command<'a, 'b> {
    guard: Option<UPIntrRefMut<'a, Controller>>,
    condvars: &'a BTreeMap<u16, Condvar>,
    sector: usize,
    buffer: Buffer<'b>,
    response: &'b mut BlkResp,
    context: *mut TaskContext,
}

impl Request for Command<'_, '_> {
    fn synchronous(&mut self) -> bool {
        let token = self.submit();
        self.guard.as_mut().unwrap().wait(token);
        self.successful()
    }

    #[inline(never)]
    #[unsafe(export_name = "virtio_submit")]
    fn submit(&mut self) -> u16 {
        let blk = self.guard.as_mut().unwrap();
        // SAFETY: the buffer and stack response outlive transfer. All access
        // until the matching used entry belongs to the device. The guard
        // prevents a completion handler from running before registration.
        unsafe {
            match &mut self.buffer {
                Buffer::Read(buf) => blk.read_block_nb(self.sector, buf, self.response),
                Buffer::Write(buf) => blk.write_block_nb(self.sector, buf, self.response),
            }
        }
    }

    #[inline(never)]
    #[unsafe(export_name = "virtio_block_on")]
    fn block_on(&mut self, token: u16) {
        self.context = self.condvars[&token].wait_no_sched();
    }

    fn unlock(&mut self) {
        drop(self.guard.take());
    }

    #[inline(never)]
    #[unsafe(export_name = "virtio_switch")]
    fn switch(&mut self) {
        schedule(self.context);
    }

    #[inline(never)]
    #[unsafe(export_name = "virtio_successful")]
    fn successful(&self) -> bool {
        Controller::successful(self.response)
    }
}

struct Completions<'a> {
    blk: &'a mut Controller,
    condvars: &'a BTreeMap<u16, Condvar>,
}

impl Used for Completions<'_> {
    fn pop(&mut self) -> (bool, u16) {
        match self.blk.pop_used() {
            Some(token) => (true, token),
            None => (false, 0),
        }
    }

    #[inline(never)]
    #[unsafe(export_name = "virtio_signal")]
    fn signal(&mut self, token: u16) {
        self.condvars[&token].signal();
    }
}

impl BlockDevice for VirtIOBlock {
    fn read_block(&self, block_id: usize, buf: &mut [u8]) {
        assert!(
            self.transfer(block_id, Buffer::Read(buf)),
            "Error when reading VirtIOBlk"
        );
    }

    fn write_block(&self, block_id: usize, buf: &[u8]) {
        assert!(
            self.transfer(block_id, Buffer::Write(buf)),
            "Error when writing VirtIOBlk"
        );
    }

    fn handle_irq(&self) {
        self.virtio_blk.exclusive_session(|blk| {
            blk.ack();
            let mut used = Completions {
                blk,
                condvars: &self.condvars,
            };
            while block::service(&mut used) {}
        });
    }
}

impl VirtIOBlock {
    fn transfer(&self, sector: usize, buffer: Buffer<'_>) -> bool {
        let asynchronous = *DEV_NON_BLOCKING_ACCESS.exclusive_access();
        let mut response = BlkResp::default();
        let mut command = Command {
            guard: Some(self.virtio_blk.exclusive_access()),
            condvars: &self.condvars,
            sector,
            buffer,
            response: &mut response,
            context: core::ptr::null_mut(),
        };
        block::transfer(&mut command, asynchronous)
    }

    pub fn new() -> Self {
        let virtio_blk = unsafe {
            UPIntrFreeCell::new(Controller::new(
                &mut *(interrupt::mmio(interrupt::BLOCK_IRQ) as usize as *mut VirtIOHeader),
            ))
        };
        let mut condvars = BTreeMap::new();
        let channels = virtio_blk.exclusive_access().virt_queue_size();
        for i in 0..channels {
            condvars.insert(i, Condvar::new());
        }
        Self {
            virtio_blk,
            condvars,
        }
    }
}
