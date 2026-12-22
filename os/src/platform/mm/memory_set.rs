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
    /// Install a newly allocated kernel stack while the kernel root is active.
    pub fn insert_framed_area(
        &mut self,
        start_va: VirtAddr,
        end_va: VirtAddr,
        permission: MapPermission,
    ) -> Option<()> {
        self.push(
            MapArea::new(start_va, end_va, MapType::Framed, permission),
            None,
        )?;
        // The next __switch may use the new stack without a satp change.
        unsafe { asm!("sfence.vma") };
        Some(())
    }

    /// Revoke a kernel stack after its owning process has been reaped.
    pub fn remove_area_with_start_vpn(&mut self, start_vpn: VirtPageNum) {
        let i = self
            .areas
            .iter()
            .position(|a| {
                a.vpn_range.get_start() == start_vpn
                    && a.map_type == MapType::Framed
                    && !a.map_perm.contains(MapPermission::U)
            })
            .expect("missing kernel stack");
        self.areas[i].unmap(&mut self.page_table);
        self.areas.remove(i);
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
        let (status, _) = frames::publish(&mut pages, first, last, permission.bits);
        if status != 2 {
            // Only newly allocated intermediate page tables may remain.
            assert!(area.data_frames.is_empty());
            return None;
        }
        area.anonymous = true;
        self.areas.push(area);
        Some(())
    }

    fn push(&mut self, mut map_area: MapArea, data: Option<&[u8]>) -> Option<()> {
        map_area.map(&mut self.page_table)?;
        if let Some(data) = data {
            map_area.copy_data(&mut self.page_table, data);
        }
        self.areas.push(map_area);
        Some(())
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
        let device = crate::kernel::block::MMIO as usize;
        memory_set
            .push(
                MapArea::new(
                    device.into(),
                    (device + PAGE_SIZE).into(),
                    MapType::Identical,
                    MapPermission::R | MapPermission::W,
                ),
                None,
            )
            .unwrap();
        // Require exact supervisor-only identity leaves for the controller,
        // both VirtQueue pages and the private staging page.
        let base = crate::platform::drivers::dma_base();
        for va in [device, base, base + PAGE_SIZE, base + 2 * PAGE_SIZE] {
            let pte = memory_set.translate(VirtAddr::from(va).floor()).unwrap();
            assert!(crate::kernel::block::direct(
                pte.bits,
                (va / PAGE_SIZE) as u64
            ));
        }
        memory_set
    }
    /// The file is an immutable snapshot. Use the same segment walk for
    /// preflight and loading so the two passes agree on every mapped byte.
    pub(in crate::platform) fn valid_elf(data: &[u8]) -> bool {
        Self::visit_elf(data, |_, _, _, _| {}).is_some()
    }

    fn visit_elf(
        data: &[u8],
        mut load: impl FnMut(u64, u64, MapPermission, &[u8]),
    ) -> Option<(u64, u64)> {
        use xmas_elf::header::{Machine, Type};
        // xmas-elf borrows aligned structures from the input. Check the
        // ELF64 little-endian header and table bounds before either cast.
        if data.len() < 64
            || data.as_ptr() as usize % 8 != 0
            || !data.starts_with(b"\x7fELF\x02\x01\x01")
        {
            return None;
        }
        let elf = xmas_elf::ElfFile::new(data).ok()?;
        let h = elf.header.pt2;
        if h.type_().as_type() != Type::Executable
            || h.machine().as_machine() != Machine::Other(243) // EM_RISCV
            || h.version() != 1
            || h.header_size() != 64
            || h.ph_entry_size() != 56
            || h.ph_offset() < 64
            || h.ph_offset() % 8 != 0
            || h.ph_offset().checked_add(56 * u64::from(h.ph_count()))? > data.len() as u64
        {
            return None;
        }
        let entry = h.entry_point();
        let mut loaded_end = 0;
        let mut executable = false;
        for i in 0..h.ph_count() {
            let ph = elf.program_header(i).ok()?;
            if ph.get_type().ok()? != xmas_elf::program::Type::Load {
                continue;
            }
            let (va, size, file, offset) = (
                ph.virtual_addr(),
                ph.mem_size(),
                ph.file_size(),
                ph.offset(),
            );
            if !image::accepts(loaded_end, va, size, file, offset, data.len() as u64) {
                return None;
            }
            let flags = ph.flags();
            // An Sv39 leaf needs R or X, and W always requires R.
            if !flags.is_read() && (flags.is_write() || !flags.is_execute()) {
                return None;
            }
            let perm = image::permissions(flags.is_read(), flags.is_write(), flags.is_execute());
            loaded_end = va + size;
            executable |= image::covers_entry(flags.is_execute(), va, loaded_end, entry);
            let bytes = &data[offset as usize..(offset + file) as usize];
            load(va, loaded_end, MapPermission::from_bits(perm)?, bytes);
        }
        (executable && entry % 2 == 0).then_some((loaded_end, entry))
    }

    /// Install the preflighted image, trampoline, stack and trap context.
    pub fn from_elf(elf_data: &[u8]) -> (Self, usize, usize) {
        let mut memory_set = Self::new_bare();
        memory_set.map_trampoline();
        let (loaded_end, entry) = Self::visit_elf(elf_data, |va, end, perm, bytes| {
            let area = MapArea::new(
                (va as usize).into(),
                (end as usize).into(),
                MapType::Framed,
                perm,
            );
            memory_set.push(area, Some(bytes)).unwrap();
        })
        .expect("preflighted ELF image");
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
    /// Fork a stable user image into new physical frames. Only the
    /// supervisor trampoline is intentionally shared. The caller patches
    /// kernel_sp and a0 in the private Trap page before publication.
    pub fn from_existed_user(parent: &Self) -> Self {
        let mut child = Self::new_bare();
        child.map_trampoline();
        for source in &parent.areas {
            assert_eq!(source.map_type, MapType::Framed);
            let mut dest = MapArea {
                anonymous: source.anonymous,
                vpn_range: source.vpn_range,
                data_frames: BTreeMap::new(),
                map_type: MapType::Framed,
                map_perm: source.map_perm,
            };
            dest.map(&mut child.page_table).expect("fork allocation");
            let start = source.vpn_range.get_start().0 as u64;
            let end = source.vpn_range.get_end().0 as u64;
            let mut copies = ForkPages {
                parent: &parent.page_table,
                child: &child.page_table,
            };
            assert_eq!(frames::duplicate(&mut copies, start, end), end);
            child.areas.push(dest);
        }
        child
    }

    /// The old user root can never be resumed after exit or exec. Clear
    /// each leaf before returning its frame, including the private Trap
    /// page. Intermediate tables remain owned by this root until Drop.
    pub fn recycle_data_pages(&mut self) {
        for area in &mut self.areas {
            assert_eq!(area.map_type, MapType::Framed);
            area.unmap(&mut self.page_table);
        }
        self.areas.clear();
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

    /// Withdraw one complete, previously published anonymous area.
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
            .find(|area| !area.anonymous && area.vpn_range.get_start() == start.floor())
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
            .find(|area| !area.anonymous && area.vpn_range.get_start() == start.floor())
        {
            // 沿用 bool 接口，将底层分配失败传回 sbrk。
            area.append_to(&mut self.page_table, new_end.ceil())
                .is_some()
        } else {
            false
        }
    }
}

/// The current hart executes in the kernel root with no concurrent
/// modification of either user tree. The frame allocator gives each
/// child VPN a fresh, exclusively owned destination.
struct ForkPages<'a> {
    parent: &'a PageTable,
    child: &'a PageTable,
}

impl crate::hal::frames::Copies for ForkPages<'_> {
    fn frames(&self, vpn: u64) -> (u64, u64) {
        let v = VirtPageNum(vpn as usize);
        let src = self.parent.translate(v).unwrap();
        let dst = self.child.translate(v).unwrap();
        assert!(src.is_valid() && dst.is_valid());
        assert_eq!(src.bits & 31, dst.bits & 31);
        (src.ppn().0 as u64, dst.ppn().0 as u64)
    }

    fn copy(&mut self, _vpn: u64, from: u64, to: u64) {
        assert_ne!(from, to);
        // The parent's frozen page and the child's private page are
        // disjoint. No data-page reference survives the copy.
        let source = unsafe { core::slice::from_raw_parts((from << 12) as *const u8, PAGE_SIZE) };
        let dest = PhysPageNum(to as usize).get_bytes_array();
        frames::copy_page(&mut ElfPage { source, dest });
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
            let Some(frame) = frame_alloc() else {
                return false;
            };
            assert!(self.area.data_frames.insert(vpn, frame).is_none());
        }
        true
    }

    fn cancel(&mut self, vpn: u64) {
        if self.area.map_type == MapType::Framed {
            assert!(self
                .area
                .data_frames
                .remove(&VirtPageNum(vpn as usize))
                .is_some());
        }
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
        // Single hart, ASID 0. Invalidate stale translations before
        // releasing the frame, including when revoking a kernel stack.
        unsafe { asm!("sfence.vma") };
    }

    fn release(&mut self, vpn: u64) {
        if self.area.map_type == MapType::Framed {
            assert!(self
                .area
                .data_frames
                .remove(&VirtPageNum(vpn as usize))
                .is_some());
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
        let stop = frames::map(&mut pages, start, end, flags);
        if stop != end {
            frames::unmap(&mut pages, start, stop);
            return None;
        }
        Some(())
    }

    fn unmap(&mut self, table: &mut PageTable) {
        let start = self.vpn_range.get_start().0 as u64;
        let end = self.vpn_range.get_end().0 as u64;
        frames::unmap(&mut AreaPages { table, area: self }, start, end);
        assert!(self.data_frames.is_empty());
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
        let (status, _) = frames::publish(&mut pages, start, end.0 as u64, flags);
        if status != 2 {
            return None;
        }
        self.vpn_range = VPNRange::new(self.vpn_range.get_start(), end);
        Some(())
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
pub fn kernel_stack_position(kstack_id: usize) -> (usize, usize) {
    let top = crate::kernel::context::stack_top(kstack_id as u64) as usize;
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
