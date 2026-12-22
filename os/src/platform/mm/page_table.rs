//! Implementation of [`PageTableEntry`] and [`PageTable`].

use super::{frame_alloc, FrameTracker, PhysAddr, PhysPageNum, VirtPageNum};
use crate::hal::walk::PhysMem;
use crate::kernel::mm::{pte, walk};
use alloc::vec;
use alloc::vec::Vec;
use bitflags::*;

bitflags! {
    /// page table entry flags
    pub struct PTEFlags: u8 {
        /// Valid
        const V = 1 << 0;
        /// Readable
        const R = 1 << 1;
        /// Writable
        const W = 1 << 2;
        /// eXecutable
        const X = 1 << 3;
        /// User
        const U = 1 << 4;
        /// Global
        const G = 1 << 5;
        /// Accessed
        const A = 1 << 6;
        /// Dirty
        const D = 1 << 7;
    }
}

#[derive(Copy, Clone)]
#[repr(C)]
/// page table entry structure
pub struct PageTableEntry {
    /// bits of page table entry
    pub bits: u64,
}

impl PageTableEntry {
    /// Create a new page table entry
    pub fn new(ppn: PhysPageNum, flags: PTEFlags) -> Self {
        PageTableEntry {
            bits: pte::encode(ppn.0 as u64, flags.bits()),
        }
    }
    /// Create an empty page table entry
    pub fn empty() -> Self {
        PageTableEntry { bits: 0 }
    }
    /// Get the physical page number from the page table entry
    pub fn ppn(&self) -> PhysPageNum {
        PhysPageNum(walk::ppn(self.bits) as usize)
    }
    /// Get the flags from the page table entry
    pub fn flags(&self) -> PTEFlags {
        PTEFlags::from_bits(self.bits as u8).unwrap()
    }
    /// The page pointered by page table entry is valid?
    pub fn is_valid(&self) -> bool {
        (self.flags() & PTEFlags::V) != PTEFlags::empty()
    }
    /// The page pointered by page table entry is readable?
    pub fn readable(&self) -> bool {
        (self.flags() & PTEFlags::R) != PTEFlags::empty()
    }
    /// The page pointered by page table entry is writable?
    pub fn writable(&self) -> bool {
        (self.flags() & PTEFlags::W) != PTEFlags::empty()
    }
    /// The page pointered by page table entry is executable?
    pub fn executable(&self) -> bool {
        (self.flags() & PTEFlags::X) != PTEFlags::empty()
    }
}

/// page table structure
pub struct PageTable {
    root_ppn: PhysPageNum,
    frames: Vec<FrameTracker>,
}

/// 页表创建与查询；建立映射时通过 Option 传递物理页分配失败。
impl PageTable {
    /// Create a new page table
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
            root_ppn: PhysPageNum::from(satp & ((1usize << 44) - 1)),
            frames: Vec::new(),
        }
    }
    /// The two intermediate links are created lazily. A table installed
    /// before a later allocation fails remains owned by self.frames.
    fn leaf_mut(&mut self, vpn: VirtPageNum, create: bool) -> Option<&mut PageTableEntry> {
        let [top, middle, leaf] = vpn.indexes();
        let mut page = self.root_ppn;
        for index in [top, middle] {
            let link = &mut page.get_pte_array()[index];
            if !link.is_valid() {
                if !create {
                    return None;
                }
                let frame = frame_alloc()?;
                assert!(pte::publish(&mut link.bits, frame.ppn.0 as u64, 0));
                self.frames.push(frame);
            }
            page = link.ppn();
        }
        Some(&mut page.get_pte_array()[leaf])
    }

    /// Install a leaf without replacing an existing valid mapping.
    pub fn map(&mut self, vpn: VirtPageNum, ppn: PhysPageNum, flags: PTEFlags) -> Option<()> {
        let slot = self.leaf_mut(vpn, true)?;
        pte::publish(&mut slot.bits, ppn.0 as u64, flags.bits()).then_some(())
    }

    /// Clear the leaf before returning the corresponding frame.
    pub fn unmap(&mut self, vpn: VirtPageNum) {
        let slot = self.leaf_mut(vpn, false).unwrap();
        assert!(pte::revoke(&mut slot.bits), "invalid vpn {:?}", vpn);
    }
    /// get the page table entry from the virtual page number
    pub fn translate(&self, vpn: VirtPageNum) -> Option<PageTableEntry> {
        let (slot, bits) = walk::lookup(self, self.root(), (vpn.0 as u64) << 12);
        slot.then_some(PageTableEntry { bits })
    }

    /// 按用户访问权限查询地址，返回包含页内偏移的物理地址。
    pub fn translate_user(&self, addr: usize, permission: PTEFlags) -> Option<PhysAddr> {
        let (ok, pa) = walk::translate_user(self, self.root(), addr as u64, permission.bits());
        ok.then_some(PhysAddr(pa as usize))
    }

    /// Physical page number of the root, without mode or ASID bits.
    pub(crate) fn root(&self) -> u64 {
        self.root_ppn.0 as u64
    }

    /// get the token from the page table
    pub fn token(&self) -> usize {
        pte::token(self.root()) as usize
    }
}

impl PhysMem for PageTable {
    fn read_pte(&self, page: u64, index: u64) -> u64 {
        // The shared walker follows valid links in the kernel-owned tree.
        // Each table is a resident 4 KiB frame in the kernel's direct map.
        let slot = ((page << 12) + index * 8) as *const u64;
        unsafe { slot.read_volatile() }
    }
}
