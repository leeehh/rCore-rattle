use super::BlockDevice;
use super::queue::Controller;
use crate::DEV_NON_BLOCKING_ACCESS;
use crate::board::VIRTIO_BLOCK;
use crate::sync::{Condvar, UPIntrFreeCell};
use crate::task::schedule;
use alloc::collections::BTreeMap;
use virtio_drivers::{BlkResp, VirtIOHeader};

pub struct VirtIOBlock {
    virtio_blk: UPIntrFreeCell<Controller>,
    condvars: BTreeMap<u16, Condvar>,
}

impl BlockDevice for VirtIOBlock {
    fn read_block(&self, block_id: usize, buf: &mut [u8]) {
        let mut resp = BlkResp::default();
        let nb = *DEV_NON_BLOCKING_ACCESS.exclusive_access();
        if nb {
            let task_cx_ptr = self.virtio_blk.exclusive_session(|blk| {
                let token = unsafe { blk.read_block_nb(block_id, buf, &mut resp) };
                self.condvars[&token].wait_no_sched()
            });
            schedule(task_cx_ptr);
        } else {
            let mut blk = self.virtio_blk.exclusive_access();
            let token = unsafe { blk.read_block_nb(block_id, buf, &mut resp) };
            blk.wait(token);
        }
        assert!(
            Controller::successful(&resp),
            "Error when reading VirtIOBlk"
        );
    }
    fn write_block(&self, block_id: usize, buf: &[u8]) {
        let mut resp = BlkResp::default();
        let nb = *DEV_NON_BLOCKING_ACCESS.exclusive_access();
        if nb {
            let task_cx_ptr = self.virtio_blk.exclusive_session(|blk| {
                let token = unsafe { blk.write_block_nb(block_id, buf, &mut resp) };
                self.condvars[&token].wait_no_sched()
            });
            schedule(task_cx_ptr);
        } else {
            let mut blk = self.virtio_blk.exclusive_access();
            let token = unsafe { blk.write_block_nb(block_id, buf, &mut resp) };
            blk.wait(token);
        }
        assert!(
            Controller::successful(&resp),
            "Error when writing VirtIOBlk"
        );
    }
    fn handle_irq(&self) {
        self.virtio_blk.exclusive_session(|blk| {
            blk.ack();
            while let Some(token) = blk.pop_used() {
                self.condvars.get(&token).unwrap().signal();
            }
        });
    }
}

impl VirtIOBlock {
    pub fn new() -> Self {
        let virtio_blk = unsafe {
            UPIntrFreeCell::new(Controller::new(&mut *(VIRTIO_BLOCK as *mut VirtIOHeader)))
        };
        let mut condvars = BTreeMap::new();
        let channels = virtio_blk.exclusive_access().virt_queue_size();
        for i in 0..channels {
            let condvar = Condvar::new();
            condvars.insert(i, condvar);
        }
        Self {
            virtio_blk,
            condvars,
        }
    }
}
