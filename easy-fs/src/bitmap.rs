use super::{get_block_cache, BlockDevice};
use crate::verified::bitmap::{self, Bits};
use alloc::sync::Arc;
use core::cell::Cell;

type BitmapBlock = [u64; 64];

/// Header padding bits have no corresponding data sector.
pub struct Bitmap {
    start: usize,
    capacity: usize,
}

impl Bitmap {
    pub fn new(start: usize, capacity: usize) -> Self {
        Self { start, capacity }
    }

    fn port<'a>(&'a self, device: &'a Arc<dyn BlockDevice>) -> DiskBits<'a> {
        DiskBits {
            map: self,
            device,
            last: Cell::new(None),
        }
    }

    pub fn alloc(&self, device: &Arc<dyn BlockDevice>) -> Option<usize> {
        let result = bitmap::allocate(&mut self.port(device), self.capacity as u64) as usize;
        (result < self.capacity).then_some(result)
    }

    pub fn dealloc(&self, device: &Arc<dyn BlockDevice>, bit: usize) {
        assert!(bitmap::release(
            &mut self.port(device),
            self.capacity as u64,
            bit as u64
        ));
    }

    pub fn maximum(&self) -> usize {
        self.capacity
    }
}

/// Callers hold the filesystem lock throughout one search and update.
/// A single read supplies 64 consecutive probes. No snapshot crosses operations.
struct DiskBits<'a> {
    map: &'a Bitmap,
    device: &'a Arc<dyn BlockDevice>,
    last: Cell<Option<(u64, u64)>>,
}

impl Bits for DiskBits<'_> {
    fn test(&self, bit: u64) -> bool {
        let (block, word, shift) = bitmap::split(bit);
        let key = bit / 64;
        let bits = match self.last.get() {
            Some((id, value)) if key == id => value,
            _ => {
                let value =
                    get_block_cache(self.map.start + block as usize, Arc::clone(self.device))
                        .lock()
                        .read(0, |b: &BitmapBlock| b[word as usize]);
                self.last.set(Some((key, value)));
                value
            }
        };
        bits & (1u64 << shift) != 0
    }

    fn store(&mut self, bit: u64, value: bool) {
        let (block, word, shift) = bitmap::split(bit);
        get_block_cache(self.map.start + block as usize, Arc::clone(self.device))
            .lock()
            .modify(0, |b: &mut BitmapBlock| {
                let mask = 1u64 << shift;
                let target = &mut b[word as usize];
                assert_ne!(*target & mask != 0, value);
                *target ^= mask;
            });
        self.last.set(None);
    }
}
