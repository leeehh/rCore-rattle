//! Types related to task management
use super::TaskContext;
use crate::platform::config::{MAX_SYSCALL_NUM, TRAP_CONTEXT_BASE};
use crate::platform::mm::{
    kernel_stack_position, MapPermission, MemorySet, PhysPageNum, VirtAddr, KERNEL_SPACE,
};
use crate::platform::trap::{trap_handler, TrapContext};

/// The task control block (TCB) of a task.
pub struct TaskControlBlock {
    /// Save task context
    pub task_cx: TaskContext,

    /// Application address space
    pub memory_set: MemorySet,

    /// The phys page number of trap context
    pub trap_cx_ppn: PhysPageNum,

    /// The size(top addr) of program which is loaded from elf file
    pub base_size: usize,

    /// Heap bottom
    pub heap_bottom: usize,

    /// Program break
    pub program_brk: usize,

    /// 当前任务的系统调用次数，以系统调用号作为下标。
    pub syscall_counts: [u64; MAX_SYSCALL_NUM],
}

impl TaskControlBlock {
    /// get the trap context
    pub fn get_trap_cx(&self) -> &'static mut TrapContext {
        self.trap_cx_ppn.get_mut()
    }
    /// get the user token
    pub fn get_user_token(&self) -> usize {
        self.memory_set.token()
    }
    /// Based on the elf info in program, build the contents of task in a new address space
    pub fn new(elf_data: &[u8], app_id: usize) -> Self {
        // memory_set with elf program headers/trampoline/trap context/user stack
        let (memory_set, user_sp, entry_point) = MemorySet::from_elf(elf_data);
        let trap_cx_ppn = memory_set
            .translate(VirtAddr::from(TRAP_CONTEXT_BASE).into())
            .unwrap()
            .ppn();
        // map a kernel-stack in kernel space
        let (kernel_stack_bottom, kernel_stack_top) = kernel_stack_position(app_id);
        KERNEL_SPACE
            .exclusive_access()
            .insert_framed_area(
                kernel_stack_bottom.into(),
                kernel_stack_top.into(),
                MapPermission::R | MapPermission::W,
            )
            .unwrap();
        let task_control_block = Self {
            task_cx: TaskContext::goto_trap_return(kernel_stack_top),
            memory_set,
            trap_cx_ppn,
            base_size: user_sp,
            heap_bottom: user_sp,
            program_brk: user_sp,
            // 每个任务独立计数，从零开始。
            syscall_counts: [0; MAX_SYSCALL_NUM],
        };
        // prepare TrapContext in user space
        let trap_cx = task_control_block.get_trap_cx();
        *trap_cx = TrapContext::app_init_context(
            entry_point,
            user_sp,
            KERNEL_SPACE.exclusive_access().token(),
            kernel_stack_top,
            trap_handler as *const () as usize,
        );
        task_control_block
    }
    /// 为当前任务建立匿名映射，先检查整个区间，避免覆盖已有映射。
    pub fn mmap(
        &mut self,
        start: VirtAddr,
        end: VirtAddr,
        permission: MapPermission,
    ) -> Option<()> {
        self.memory_set
            .insert_anonymous_area(start, end, permission)
    }

    /// 取消当前任务的映射；先检查整个区间，存在未映射页时返回失败。
    pub fn munmap(&mut self, start: VirtAddr, end: VirtAddr) -> Option<()> {
        self.memory_set
            .remove_framed_area(start.floor(), end.ceil())
    }

    /// change the location of the program break. return None if failed.
    pub fn change_program_brk(&mut self, size: i32) -> Option<usize> {
        let old_break = self.program_brk;
        let (valid, new_brk) = crate::kernel::mm::frames::adjust(
            self.heap_bottom as u64,
            old_break as u64,
            size < 0,
            size.unsigned_abs() as u64,
        );
        if !valid {
            return None;
        }
        let result = if size < 0 {
            self.memory_set
                .shrink_to(VirtAddr(self.heap_bottom), VirtAddr(new_brk as usize))
        } else {
            self.memory_set
                .append_to(VirtAddr(self.heap_bottom), VirtAddr(new_brk as usize))
        };
        let (stored, reported) =
            crate::kernel::mm::frames::commit(old_break as u64, new_brk, result);
        self.program_brk = stored as usize;
        result.then_some(reported as usize)
    }
}
