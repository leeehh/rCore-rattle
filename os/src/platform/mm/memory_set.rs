//! Implementation of [`MapArea`] and [`MemorySet`].

use super::VPNRange;
use super::{frame_alloc, FrameTracker};
use super::{PTEFlags, PageTable, PageTableEntry};
use super::{PhysAddr, PhysPageNum, VirtAddr, VirtPageNum};
use crate::kernel::mm::elf as image;
use crate::kernel::mm::frames;
use crate::platform::config::{
    KERNEL_STACK_SIZE, MEMORY_END, PAGE_SIZE, TRAMPOLINE, TRAP_CONTEXT_BASE, USER_STACK_SIZE,
};
use crate::platform::sync::UPSafeCell;
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::arch::asm;
use lazy_static::*;
use riscv::register::satp;

extern "C" {
    fn stext();
    fn etext();
    fn srodata();
    fn erodata();
    fn sdata();
    fn edata();
    fn sbss_with_stack();
    fn ebss();
    fn ekernel();
    fn strampoline();
}

lazy_static! {
    /// The kernel's initial memory mapping(kernel address space)
    pub static ref KERNEL_SPACE: Arc<UPSafeCell<MemorySet>> =
        Arc::new(unsafe { UPSafeCell::new(MemorySet::new_kernel()) });
}
/// address space
pub struct MemorySet {
    page_table: PageTable,
    areas: Vec<MapArea>,
}

impl MemorySet {
    /// Create a new empty `MemorySet`.
    pub fn new_bare() -> Self {
        Self {
            page_table: PageTable::new(),
            areas: Vec::new(),
        }
    }
    /// Get the page table token
    pub fn token(&self) -> usize {
        self.page_table.token()
    }
    /// 插入已确认没有冲突的 Framed 区域，分配失败时返回 None。
    pub fn insert_framed_area(
        &mut self,
        start_va: VirtAddr,
        end_va: VirtAddr,
        permission: MapPermission,
    ) -> Option<()> {
        self.push(
            MapArea::new(start_va, end_va, MapType::Framed, permission),
            None,
        )
    }
    /// Track only successful user mmap areas as eligible for munmap.
    pub fn insert_anonymous_area(
        &mut self,
        start: VirtAddr,
        end: VirtAddr,
        permission: MapPermission,
    ) -> Option<()> {
        let mut area = MapArea::new(start, end, MapType::Framed, permission);
        let (first, last) = (start.floor().0 as u64, end.ceil().0 as u64);
        let mut pages = AreaPages {
            table: &mut self.page_table,
            area: &mut area,
        };
        let (status, _, recorded) =
            frames::publish(&mut pages, first, last, permission.bits, false);
        if status == 0 {
            return None;
        }
        // Keep a partial area's installed prefix and frame trackers on failure.
        area.vpn_range = VPNRange::new(start.floor(), VirtPageNum(recorded as usize));
        area.anonymous = status == 2;
        self.areas.push(area);
        (status == 2).then_some(())
    }

    fn push(&mut self, mut map_area: MapArea, data: Option<&[u8]>) -> Option<()> {
        let result = map_area.map(&mut self.page_table);
        if result.is_some() {
            if let Some(data) = data {
                map_area.copy_data(&mut self.page_table, data);
            }
        }
        // 按题目简化：失败时保留已分配的页与已有映射，不回滚或回收。
        self.areas.push(map_area);
        result
    }
    /// Mention that trampoline is not collected by areas.
    fn map_trampoline(&mut self) {
        self.page_table
            .map(
                VirtAddr::from(TRAMPOLINE).into(),
                PhysAddr::from(strampoline as *const () as usize).into(),
                PTEFlags::R | PTEFlags::X,
            )
            .unwrap();
    }
    /// Without kernel stacks.
    pub fn new_kernel() -> Self {
        let mut memory_set = Self::new_bare();
        // map trampoline
        memory_set.map_trampoline();
        // map kernel sections
        info!(
            ".text [{:#x}, {:#x})",
            stext as *const () as usize, etext as *const () as usize
        );
        info!(
            ".rodata [{:#x}, {:#x})",
            srodata as *const () as usize, erodata as *const () as usize
        );
        info!(
            ".data [{:#x}, {:#x})",
            sdata as *const () as usize, edata as *const () as usize
        );
        info!(
            ".bss [{:#x}, {:#x})",
            sbss_with_stack as *const () as usize, ebss as *const () as usize
        );
        info!("mapping .text section");
        memory_set
            .push(
                MapArea::new(
                    (stext as *const () as usize).into(),
                    (etext as *const () as usize).into(),
                    MapType::Identical,
                    MapPermission::R | MapPermission::X,
                ),
                None,
            )
            .unwrap();
        info!("mapping .rodata section");
        memory_set
            .push(
                MapArea::new(
                    (srodata as *const () as usize).into(),
                    (erodata as *const () as usize).into(),
                    MapType::Identical,
                    MapPermission::R,
                ),
                None,
            )
            .unwrap();
        info!("mapping .data section");
        memory_set
            .push(
                MapArea::new(
                    (sdata as *const () as usize).into(),
                    (edata as *const () as usize).into(),
                    MapType::Identical,
                    MapPermission::R | MapPermission::W,
                ),
                None,
            )
            .unwrap();
        info!("mapping .bss section");
        memory_set
            .push(
                MapArea::new(
                    (sbss_with_stack as *const () as usize).into(),
                    (ebss as *const () as usize).into(),
                    MapType::Identical,
                    MapPermission::R | MapPermission::W,
                ),
                None,
            )
            .unwrap();
        info!("mapping physical memory");
        memory_set
            .push(
                MapArea::new(
                    (ekernel as *const () as usize).into(),
                    MEMORY_END.into(),
                    MapType::Identical,
                    MapPermission::R | MapPermission::W,
                ),
                None,
            )
            .unwrap();
        memory_set
    }
    /// Include sections in elf and trampoline and TrapContext and user stack,
    /// also returns user_sp_base and entry point.
    pub fn from_elf(elf_data: &[u8]) -> (Self, usize, usize) {
        let mut memory_set = Self::new_bare();
        // map trampoline
        memory_set.map_trampoline();
        // map program headers of elf, with U flag
        let elf = xmas_elf::ElfFile::new(elf_data).unwrap();
        let elf_header = elf.header;
        let magic = elf_header.pt1.magic;
        assert_eq!(magic, [0x7f, 0x45, 0x4c, 0x46], "invalid elf!");
        let entry = elf.header.pt2.entry_point();
        let mut loaded_end = 0;
        let mut executable = false;
        for i in 0..elf.header.pt2.ph_count() {
            let ph = elf.program_header(i).unwrap();
            if ph.get_type().unwrap() != xmas_elf::program::Type::Load {
                continue;
            }
            let (va, size, file, offset) = (
                ph.virtual_addr(),
                ph.mem_size(),
                ph.file_size(),
                ph.offset(),
            );
            assert!(
                image::accepts(loaded_end, va, size, file, offset, elf.input.len() as u64),
                "invalid or overlapping ELF segment"
            );
            let flags = ph.flags();
            let perm = image::permissions(flags.is_read(), flags.is_write(), flags.is_execute());
            loaded_end = va + size;
            executable |= image::covers_entry(flags.is_execute(), va, loaded_end, entry);
            let area = MapArea::new(
                (va as usize).into(),
                (loaded_end as usize).into(),
                MapType::Framed,
                MapPermission::from_bits(perm).unwrap(),
            );
            let bytes = &elf.input[offset as usize..(offset + file) as usize];
            memory_set.push(area, Some(bytes)).unwrap();
        }
        assert!(executable, "ELF entry must lie inside executable PT_LOAD");
        let (_, bottom, top) = image::layout(loaded_end);
        let (user_stack_bottom, user_stack_top) = (bottom as usize, top as usize);
        assert_eq!(user_stack_top - user_stack_bottom, USER_STACK_SIZE);
        memory_set
            .push(
                MapArea::new(
                    user_stack_bottom.into(),
                    user_stack_top.into(),
                    MapType::Framed,
                    MapPermission::R | MapPermission::W | MapPermission::U,
                ),
                None,
            )
            .unwrap();
        // used in sbrk
        memory_set
            .push(
                MapArea::new(
                    user_stack_top.into(),
                    user_stack_top.into(),
                    MapType::Framed,
                    MapPermission::R | MapPermission::W | MapPermission::U,
                ),
                None,
            )
            .unwrap();
        // map TrapContext
        memory_set
            .push(
                MapArea::new(
                    TRAP_CONTEXT_BASE.into(),
                    TRAMPOLINE.into(),
                    MapType::Framed,
                    MapPermission::R | MapPermission::W,
                ),
                None,
            )
            .unwrap();
        (memory_set, user_stack_top, entry as usize)
    }
    /// Change page table by writing satp CSR Register.
    pub fn activate(&self) {
        let satp = self.page_table.token();
        unsafe {
            satp::write(satp);
            asm!("sfence.vma");
        }
    }
    /// Translate a virtual page number to a page table entry
    pub fn translate(&self, vpn: VirtPageNum) -> Option<PageTableEntry> {
        self.page_table.translate(vpn)
    }

    /// 按完整逻辑段取消映射：先解除页表映射，再从 areas 删除。
    pub fn remove_framed_area(&mut self, start: VirtPageNum, end: VirtPageNum) -> Option<()> {
        let index = self.areas.iter().position(|area| {
            frames::removable(
                area.anonymous,
                area.vpn_range.get_start().0 as u64,
                area.vpn_range.get_end().0 as u64,
                start.0 as u64,
                end.0 as u64,
            )
        })?;
        let mut pages = AreaPages {
            table: &mut self.page_table,
            area: &mut self.areas[index],
        };
        if !frames::withdraw(&mut pages, start.0 as u64, end.0 as u64) {
            return None;
        }
        self.areas.remove(index);
        Some(())
    }

    /// shrink the area to new_end
    #[allow(unused)]
    pub fn shrink_to(&mut self, start: VirtAddr, new_end: VirtAddr) -> bool {
        if let Some(area) = self
            .areas
            .iter_mut()
            .find(|area| area.vpn_range.get_start() == start.floor())
        {
            area.shrink_to(&mut self.page_table, new_end.ceil());
            true
        } else {
            false
        }
    }

    /// append the area to new_end
    #[allow(unused)]
    pub fn append_to(&mut self, start: VirtAddr, new_end: VirtAddr) -> bool {
        if let Some(area) = self
            .areas
            .iter_mut()
            .find(|area| area.vpn_range.get_start() == start.floor())
        {
            // 沿用 bool 接口，将底层分配失败传回 sbrk。
            area.append_to(&mut self.page_table, new_end.ceil())
                .is_some()
        } else {
            false
        }
    }
}
/// map area structure, controls a contiguous piece of virtual memory
pub struct MapArea {
    anonymous: bool,
    vpn_range: VPNRange,
    data_frames: BTreeMap<VirtPageNum, FrameTracker>,
    map_type: MapType,
    map_perm: MapPermission,
}

impl crate::hal::frames::LeafView for AreaPages<'_> {
    fn valid(&self, vpn: u64) -> bool {
        self.table
            .translate(VirtPageNum(vpn as usize))
            .is_some_and(|pte| pte.is_valid())
    }
}

/// Exclusive access to the page table and the area's frame trackers.
struct AreaPages<'a> {
    table: &'a mut PageTable,
    area: &'a mut MapArea,
}

impl crate::hal::frames::Pages for AreaPages<'_> {
    fn reserve(&mut self, vpn: u64) -> bool {
        let vpn = VirtPageNum(vpn as usize);
        if self.area.map_type == MapType::Framed {
            // A failed intermediate allocation can leave this frame staged.
            // Never drop the owner of a page still reachable by its PTE.
            if !self.area.data_frames.contains_key(&vpn) {
                let Some(frame) = frame_alloc() else {
                    return false;
                };
                self.area.data_frames.insert(vpn, frame);
            }
        }
        true
    }

    fn install(&mut self, vpn: u64, flags_with_v: u8) -> bool {
        let vpn = VirtPageNum(vpn as usize);
        let ppn = match self.area.map_type {
            MapType::Identical => PhysPageNum(vpn.0),
            MapType::Framed => self.area.data_frames[&vpn].ppn,
        };
        let flags = PTEFlags::from_bits(flags_with_v).unwrap();
        self.table.map(vpn, ppn, flags).is_some()
    }

    fn clear_leaf(&mut self, vpn: u64) {
        self.table.unmap(VirtPageNum(vpn as usize));
    }

    fn release(&mut self, vpn: u64) {
        if self.area.map_type == MapType::Framed {
            self.area.data_frames.remove(&VirtPageNum(vpn as usize));
        }
    }
}

impl MapArea {
    pub fn new(
        start_va: VirtAddr,
        end_va: VirtAddr,
        map_type: MapType,
        map_perm: MapPermission,
    ) -> Self {
        let start_vpn: VirtPageNum = start_va.floor();
        let end_vpn: VirtPageNum = end_va.ceil();
        Self {
            anonymous: false,
            vpn_range: VPNRange::new(start_vpn, end_vpn),
            data_frames: BTreeMap::new(),
            map_type,
            map_perm,
        }
    }
    /// ELF and kernel layout have already been validated by their caller.
    pub fn map(&mut self, table: &mut PageTable) -> Option<()> {
        let start = self.vpn_range.get_start().0 as u64;
        let end = self.vpn_range.get_end().0 as u64;
        let flags = self.map_perm.bits;
        let mut pages = AreaPages { table, area: self };
        (frames::map(&mut pages, start, end, flags) == end).then_some(())
    }

    pub fn shrink_to(&mut self, table: &mut PageTable, end: VirtPageNum) {
        let old = self.vpn_range.get_end().0 as u64;
        let mut pages = AreaPages { table, area: self };
        frames::unmap(&mut pages, end.0 as u64, old);
        self.vpn_range = VPNRange::new(self.vpn_range.get_start(), end);
    }

    /// Commit the heap endpoint only after every new leaf has been installed.
    pub fn append_to(&mut self, table: &mut PageTable, end: VirtPageNum) -> Option<()> {
        let start = self.vpn_range.get_end().0 as u64;
        let flags = self.map_perm.bits;
        let mut pages = AreaPages { table, area: self };
        let (status, _, recorded) = frames::publish(&mut pages, start, end.0 as u64, flags, true);
        self.vpn_range = VPNRange::new(self.vpn_range.get_start(), VirtPageNum(recorded as usize));
        (status == 2).then_some(())
    }

    /// Fill every private segment page, including the file tail and BSS.
    pub fn copy_data(&mut self, page_table: &mut PageTable, mut data: &[u8]) {
        assert_eq!(self.map_type, MapType::Framed);
        for vpn in self.vpn_range {
            let pte = page_table.translate(vpn).unwrap();
            assert!(pte.is_valid());
            let count = data.len().min(PAGE_SIZE);
            let (source, remaining) = data.split_at(count);
            let mut page = ElfPage {
                source,
                dest: pte.ppn().get_bytes_array(),
            };
            image::load(&mut page, count as u64);
            data = remaining;
        }
        assert!(data.is_empty());
    }
}

// PT_LOAD destinations are fresh frames. The source is the read-only view
// of the embedded application, outside the frame allocator's range.
struct ElfPage<'a> {
    source: &'a [u8],
    dest: &'a mut [u8],
}

impl crate::hal::elf::Page for ElfPage<'_> {
    fn read(&self, offset: u64) -> u8 {
        self.source[offset as usize]
    }

    fn write(&mut self, offset: u64, value: u8) {
        self.dest[offset as usize] = value;
    }
}

#[derive(Copy, Clone, PartialEq, Debug)]
/// map type for memory set: identical or framed
pub enum MapType {
    Identical,
    Framed,
}

bitflags! {
    /// map permission corresponding to that in pte: `R W X U`
    pub struct MapPermission: u8 {
        ///Readable
        const R = 1 << 1;
        ///Writable
        const W = 1 << 2;
        ///Excutable
        const X = 1 << 3;
        ///Accessible in U mode
        const U = 1 << 4;
    }
}

/// Return (bottom, top) of a kernel stack in kernel space.
pub fn kernel_stack_position(app_id: usize) -> (usize, usize) {
    let top = crate::kernel::context::stack_top(app_id as u64) as usize;
    let bottom = top - KERNEL_STACK_SIZE;
    (bottom, top)
}

/// remap test in kernel space
#[allow(unused)]
pub fn remap_test() {
    let mut kernel_space = KERNEL_SPACE.exclusive_access();
    let mid_text: VirtAddr =
        ((stext as *const () as usize + etext as *const () as usize) / 2).into();
    let mid_rodata: VirtAddr =
        ((srodata as *const () as usize + erodata as *const () as usize) / 2).into();
    let mid_data: VirtAddr =
        ((sdata as *const () as usize + edata as *const () as usize) / 2).into();
    assert!(!kernel_space
        .page_table
        .translate(mid_text.floor())
        .unwrap()
        .writable(),);
    assert!(!kernel_space
        .page_table
        .translate(mid_rodata.floor())
        .unwrap()
        .writable(),);
    assert!(!kernel_space
        .page_table
        .translate(mid_data.floor())
        .unwrap()
        .executable(),);
    println!("remap_test passed!");
}
