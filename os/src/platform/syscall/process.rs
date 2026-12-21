//! Process management syscalls
use crate::hal::walk::UserBytes;
use crate::kernel::mm::walk;
use crate::platform::mm::{MapPermission, PageTable};
use crate::platform::task::{
    change_program_brk, current_syscall_count, current_user_token, exit_current_and_run_next,
    mmap_current_task, munmap_current_task, suspend_current_and_run_next,
};
use crate::platform::timer::get_time_us;

#[repr(C)]
#[derive(Debug)]
pub struct TimeVal {
    pub sec: usize,
    pub usec: usize,
}

/// task exits and submit an exit code
pub fn sys_exit(_exit_code: i32) -> ! {
    trace!("kernel: sys_exit");
    exit_current_and_run_next()
}

/// current task gives up resources for other tasks
pub fn sys_yield() -> isize {
    trace!("kernel: sys_yield");
    suspend_current_and_run_next();
    0
}

// During these synchronous calls the current user address space is stable.
// Raw pointers are used only after checking the full user access in walk.rs.
struct DirectBytes;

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

    fn copy_time(&mut self, dst: u64, off: u64, len: u64, sec: u64, usec: u64) {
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

/// Check the current task's user mappings before a direct-map byte access.
pub fn sys_trace(trace_request: usize, id: usize, data: usize) -> isize {
    trace!("kernel: sys_trace");
    match trace_request {
        0 | 1 => {
            let table = PageTable::from_token(current_user_token());
            walk::trace(
                &table,
                &mut DirectBytes,
                table.root(),
                trace_request == 1,
                id as u64,
                data as u64,
            ) as isize
        }
        // The syscall dispatcher has already counted this request.
        2 => current_syscall_count(id) as isize,
        _ => -1,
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
            mmap_current_task(start.into(), (end as usize).into(), permission).map_or(-1, |_| 0)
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
        2 => munmap_current_task(start.into(), (end as usize).into()).map_or(-1, |_| 0),
        _ => -1,
    }
}
/// change data segment size
pub fn sys_sbrk(size: i32) -> isize {
    trace!("kernel: sys_sbrk");
    if let Some(old_brk) = change_program_brk(size) {
        old_brk as isize
    } else {
        -1
    }
}
