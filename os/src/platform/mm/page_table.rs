use super::{FrameTracker, PhysAddr, PhysPageNum, StepByOne, VirtAddr, VirtPageNum, frame_alloc};
use crate::hal::walk::PhysMem;
use crate::kernel::mm::{pte, walk};
use crate::platform::config::PAGE_SIZE_BITS;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use bitflags::*;

bitflags! {
    pub struct PTEFlags: u8 {
        const V = 1 << 0;
        const R = 1 << 1;
        const W = 1 << 2;
        const X = 1 << 3;
        const U = 1 << 4;
        const G = 1 << 5;
        const A = 1 << 6;
        const D = 1 << 7;
    }
}

#[derive(Copy, Clone)]
#[repr(C)]
pub struct PageTableEntry {
    bits: u64,
}

impl PageTableEntry {
    pub fn ppn(&self) -> PhysPageNum {
        PhysPageNum(pte::ppn(self.bits) as usize)
    }
    pub fn flags(&self) -> PTEFlags {
        PTEFlags::from_bits(pte::flags(self.bits)).unwrap()
    }
    pub fn is_valid(&self) -> bool {
        (self.flags() & PTEFlags::V) != PTEFlags::empty()
    }
    pub fn readable(&self) -> bool {
        (self.flags() & PTEFlags::R) != PTEFlags::empty()
    }
    pub fn writable(&self) -> bool {
        (self.flags() & PTEFlags::W) != PTEFlags::empty()
    }
    pub fn executable(&self) -> bool {
        (self.flags() & PTEFlags::X) != PTEFlags::empty()
    }
}

pub struct PageTable {
    root_ppn: PhysPageNum,
    frames: Vec<FrameTracker>,
}

/// Assume that it won't oom when creating/mapping.
impl PageTable {
    pub fn new() -> Self {
        let frame = frame_alloc().unwrap();
        PageTable {
            root_ppn: frame.ppn,
            frames: vec![frame],
        }
    }
    /// Temporarily used to get arguments from user space.
    pub fn from_token(satp: usize) -> Self {
        Self {
            root_ppn: PhysPageNum(pte::root(satp as u64) as usize),
            frames: Vec::new(),
        }
    }
    /// Only this path can allocate intermediate frames. A newly published
    /// table link carries V and no leaf permissions.
    fn find_pte_create(&mut self, vpn: VirtPageNum) -> &mut PageTableEntry {
        let [top, middle, leaf] = vpn.indexes();
        let mut page = self.root_ppn;
        for index in [top, middle] {
            let link = &mut page.get_pte_array()[index];
            if !link.is_valid() {
                let frame = frame_alloc().unwrap();
                assert!(pte::publish(&mut link.bits, frame.ppn.0 as u64, 0));
                self.frames.push(frame);
            }
            page = link.ppn();
        }
        &mut page.get_pte_array()[leaf]
    }
    pub fn map(&mut self, vpn: VirtPageNum, ppn: PhysPageNum, flags: PTEFlags) {
        let leaf = self.find_pte_create(vpn);
        assert!(
            pte::publish(&mut leaf.bits, ppn.0 as u64, flags.bits()),
            "vpn {:?} is mapped before mapping",
            vpn
        );
    }
    pub fn unmap(&mut self, vpn: VirtPageNum) {
        let va = (vpn.0 as u64) << PAGE_SIZE_BITS;
        let (found, page, index) = walk::slot(self, self.root_ppn.0 as u64, va);
        assert!(found, "vpn {:?} has no leaf table", vpn);
        let leaf = &mut PhysPageNum(page as usize).get_pte_array()[index as usize];
        assert!(
            pte::revoke(&mut leaf.bits),
            "vpn {:?} is invalid before unmapping",
            vpn
        );
    }
    pub fn translate(&self, vpn: VirtPageNum) -> Option<PageTableEntry> {
        let va = (vpn.0 as u64) << PAGE_SIZE_BITS;
        let (found, bits) = walk::lookup(self, self.root_ppn.0 as u64, va);
        found.then_some(PageTableEntry { bits })
    }
    pub fn translate_va(&self, va: VirtAddr) -> Option<PhysAddr> {
        let (found, pa) = walk::translate_va(self, self.root_ppn.0 as u64, va.0 as u64);
        found.then_some(PhysAddr(pa as usize))
    }
    pub fn token(&self) -> usize {
        pte::token(self.root_ppn.0 as u64) as usize
    }
}

impl PhysMem for PageTable {
    fn read_pte(&self, page: u64, index: u64) -> u64 {
        // The root and reachable child tables are resident, direct-mapped
        // 4 KiB frames. Read one word without borrowing the entire frame.
        let slot = ((page << PAGE_SIZE_BITS) as *const PageTableEntry).wrapping_add(index as usize);
        unsafe { slot.read_volatile().bits }
    }
}

pub fn translated_byte_buffer(token: usize, ptr: *const u8, len: usize) -> Vec<&'static mut [u8]> {
    let page_table = PageTable::from_token(token);
    let mut start = ptr as usize;
    let end = start + len;
    let mut v = Vec::new();
    while start < end {
        let start_va = VirtAddr::from(start);
        let mut vpn = start_va.floor();
        let ppn = page_table.translate(vpn).unwrap().ppn();
        vpn.step();
        let mut end_va: VirtAddr = vpn.into();
        end_va = end_va.min(VirtAddr::from(end));
        if end_va.page_offset() == 0 {
            v.push(&mut ppn.get_bytes_array()[start_va.page_offset()..]);
        } else {
            v.push(&mut ppn.get_bytes_array()[start_va.page_offset()..end_va.page_offset()]);
        }
        start = end_va.into();
    }
    v
}

/// Load a string from other address spaces into kernel space without an end `\0`.
pub fn translated_str(token: usize, ptr: *const u8) -> String {
    let page_table = PageTable::from_token(token);
    let mut string = String::new();
    let mut va = ptr as usize;
    loop {
        let ch: u8 = *(page_table
            .translate_va(VirtAddr::from(va))
            .unwrap()
            .get_mut());
        if ch == 0 {
            break;
        }
        string.push(ch as char);
        va += 1;
    }
    string
}

pub fn translated_ref<T>(token: usize, ptr: *const T) -> &'static T {
    let page_table = PageTable::from_token(token);
    page_table
        .translate_va(VirtAddr::from(ptr as usize))
        .unwrap()
        .get_ref()
}

pub fn translated_refmut<T>(token: usize, ptr: *mut T) -> &'static mut T {
    let page_table = PageTable::from_token(token);
    let va = ptr as usize;
    page_table
        .translate_va(VirtAddr::from(va))
        .unwrap()
        .get_mut()
}

pub struct UserBuffer {
    pub buffers: Vec<&'static mut [u8]>,
}

impl UserBuffer {
    pub fn new(buffers: Vec<&'static mut [u8]>) -> Self {
        Self { buffers }
    }
    pub fn len(&self) -> usize {
        let mut total: usize = 0;
        for b in self.buffers.iter() {
            total += b.len();
        }
        total
    }
}

impl IntoIterator for UserBuffer {
    type Item = *mut u8;
    type IntoIter = UserBufferIterator;
    fn into_iter(self) -> Self::IntoIter {
        UserBufferIterator {
            buffers: self.buffers,
            current_buffer: 0,
            current_idx: 0,
        }
    }
}

pub struct UserBufferIterator {
    buffers: Vec<&'static mut [u8]>,
    current_buffer: usize,
    current_idx: usize,
}

impl Iterator for UserBufferIterator {
    type Item = *mut u8;
    fn next(&mut self) -> Option<Self::Item> {
        if self.current_buffer >= self.buffers.len() {
            None
        } else {
            let r = &mut self.buffers[self.current_buffer][self.current_idx] as *mut _;
            if self.current_idx + 1 == self.buffers[self.current_buffer].len() {
                self.current_idx = 0;
                self.current_buffer += 1;
            } else {
                self.current_idx += 1;
            }
            Some(r)
        }
    }
}
