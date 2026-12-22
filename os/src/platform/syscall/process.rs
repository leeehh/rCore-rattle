//! Process management syscalls
use crate::hal::walk::UserBytes;
use crate::kernel::mm::walk;
use crate::kernel::process;
use crate::platform::mm::{MapPermission, PageTable};
use crate::platform::task::{
    current_task, current_user_token, exit_current_and_run_next, publish,
    suspend_current_and_run_next, TaskControlBlock, TaskControlBlockInner,
};
use crate::platform::timer::get_time_us;
use alloc::sync::Arc;

#[repr(C)]
#[derive(Debug)]
pub struct TimeVal {
    pub sec: usize,
    pub usec: usize,
}

/// task exits and submit an exit code
pub fn sys_exit(exit_code: i32) -> ! {
    trace!("kernel: sys_exit");
    exit_current_and_run_next(exit_code)
}

/// current task gives up resources for other tasks
pub fn sys_yield() -> isize {
    trace!("kernel: sys_yield");
    suspend_current_and_run_next();
    0
}

// During these synchronous calls the current user address space is stable.
// Raw pointers are used only after checking the full user access in walk.rs.
pub(super) struct DirectBytes;

impl crate::hal::argv::Source for DirectBytes {
    fn load(&self, pa: u64) -> u8 {
        self.read_user_byte(pa)
    }
}

impl UserBytes for DirectBytes {
    fn read_user_byte(&self, pa: u64) -> u8 {
        unsafe { (pa as *const u8).read_volatile() }
    }

    fn write_user_byte(&mut self, pa: u64, value: u8) {
        unsafe { (pa as *mut u8).write_volatile(value) }
    }

    fn sample_us(&self) -> u64 {
        get_time_us() as u64
    }

    fn copy_le(&mut self, dst: u64, off: u64, len: u64, sec: u64, usec: u64) {
        // RV64 TimeVal is two little-endian 64-bit words with no padding.
        let words = [sec.to_le(), usec.to_le()];
        let src = words.as_ptr().cast::<u8>();
        unsafe {
            core::ptr::copy_nonoverlapping(src.add(off as usize), dst as *mut u8, len as usize)
        }
    }
}

/// Preflight all destination pages, then copy one or two TimeVal fragments.
pub fn sys_get_time(ts: *mut TimeVal, _tz: usize) -> isize {
    trace!("kernel: sys_get_time");
    let table = PageTable::from_token(current_user_token());
    walk::get_time(&table, &mut DirectBytes, table.root(), ts as u64) as isize
}

pub fn sys_fork() -> isize {
    let parent = current_task().unwrap();
    let child = parent.fork();
    publish(&parent, child)
}

pub fn sys_spawn(path: usize) -> isize {
    let Some(elf) = super::fs::name(path).and_then(|n| crate::platform::fs::image(&n)) else {
        return -1;
    };
    let parent = current_task().unwrap();
    let child = Arc::new(TaskControlBlock::new(&elf));
    publish(&parent, child)
}

pub fn sys_exec(path: usize, args: usize) -> isize {
    let Some(elf) = super::fs::name(path).and_then(|n| crate::platform::fs::image(&n)) else {
        return -1;
    };
    current_task().unwrap().exec(&elf, args, &DirectBytes)
}

pub fn sys_set_priority(bits: usize) -> isize {
    if !crate::kernel::task::valid_priority(bits as u64) {
        return -1;
    }
    current_task().unwrap().inner_exclusive_access().prio = bits;
    bits as isize
}

impl crate::hal::process::Children for TaskControlBlockInner {
    fn child(&self, index: u64) -> (u64, bool) {
        let child = &self.children[index as usize];
        (
            child.getpid() as u64,
            child.inner_exclusive_access().is_zombie(),
        )
    }
}

struct Collection<'a> {
    parent: &'a mut TaskControlBlockInner,
    dst: u64,
}

impl crate::hal::process::Reap for Collection<'_> {
    fn write(&mut self, code: u32) -> bool {
        let table = PageTable::from_token(self.parent.memory_set.token());
        crate::kernel::syscall::write_exit(&table, &mut DirectBytes, table.root(), self.dst, code)
    }
    fn remove(&mut self, index: u64) {
        let child = self.parent.children.remove(index as usize);
        assert_eq!(Arc::strong_count(&child), 1);
        // Dropping this final reference returns the PID and guarded stack.
    }
}

pub fn sys_waitpid(wanted: usize, addr: usize) -> isize {
    let parent = current_task().unwrap();
    let mut inner = parent.inner_exclusive_access();
    let (tag, index) = process::wait(&*inner, inner.children.len() as u64, wanted as u64);
    match tag {
        0 => -1,
        1 => -2,
        _ => {
            let child = &inner.children[index as usize];
            let pid = child.getpid();
            let code = child.inner_exclusive_access().exit_code;
            let mut port = Collection {
                parent: &mut inner,
                dst: addr as u64,
            };
            if process::collect(&mut port, index, code as u32) {
                pid as isize
            } else {
                -1
            }
        }
    }
}

/// 按指定权限申请匿名映射，参数错误、映射冲突或物理页不足时返回 -1。
pub fn sys_mmap(start: usize, len: usize, prot: usize) -> isize {
    trace!("kernel: sys_mmap");
    let (status, end, flags) =
        crate::kernel::mm::frames::request(start as u64, len as u64, prot as u64);
    match status {
        1 => 0,
        2 => {
            let permission = MapPermission::from_bits(flags).unwrap();
            current_task()
                .unwrap()
                .inner_exclusive_access()
                .memory_set
                .insert_anonymous_area(start.into(), (end as usize).into(), permission)
                .map_or(-1, |_| 0)
        }
        _ => -1,
    }
}

/// Cancel one entire anonymous mapping. Validate both endpoints before truncation.
pub fn sys_munmap(start: usize, len: usize) -> isize {
    trace!("kernel: sys_munmap");
    let (status, end, _) = crate::kernel::mm::frames::request(start as u64, len as u64, 1);
    match status {
        1 => 0,
        2 => current_task()
            .unwrap()
            .inner_exclusive_access()
            .memory_set
            .remove_framed_area(
                crate::platform::mm::VirtAddr::from(start).floor(),
                crate::platform::mm::VirtAddr::from(end as usize).ceil(),
            )
            .map_or(-1, |_| 0),
        _ => -1,
    }
}
/// change data segment size
pub fn sys_sbrk(size: i32) -> isize {
    trace!("kernel: sys_sbrk");
    if let Some(old_brk) = current_task().unwrap().change_program_brk(size) {
        old_brk as isize
    } else {
        -1
    }
}
