//! Types related to task management & Functions for completely changing TCB
use super::TaskContext;
use super::{kstack_alloc, pid_alloc, KernelStack, PidHandle};
use crate::kernel::{argv, process};
use crate::platform::config::{PAGE_SIZE, TRAP_CONTEXT_BASE};
use crate::platform::mm::{MemorySet, PTEFlags, PageTable, PhysPageNum, VirtAddr, KERNEL_SPACE};
use crate::platform::sync::UPSafeCell;
use crate::platform::trap::{trap_handler, TrapContext};
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::cell::RefMut;

/// Task control block structure
///
/// Directly save the contents that will not change during running
pub struct TaskControlBlock {
    // Immutable
    /// Process identifier
    pub pid: PidHandle,

    /// Kernel stack corresponding to PID
    pub kernel_stack: KernelStack,

    /// Mutable
    inner: UPSafeCell<TaskControlBlockInner>,
}

impl TaskControlBlock {
    /// Get the mutable reference of the inner TCB
    pub fn inner_exclusive_access(&self) -> RefMut<'_, TaskControlBlockInner> {
        self.inner.exclusive_access()
    }
    /// Get the address of app's page table
    pub fn get_user_token(&self) -> usize {
        let inner = self.inner_exclusive_access();
        inner.memory_set.token()
    }
}

pub struct TaskControlBlockInner {
    /// The physical page number of the frame where the trap context is placed
    pub trap_cx_ppn: PhysPageNum,

    /// Application data can only appear in areas
    /// where the application address space is lower than base_size
    pub base_size: usize,

    /// Save task context
    pub task_cx: TaskContext,

    /// Maintain the execution status of the current process
    pub task_status: TaskStatus,

    /// Accumulated scheduling stride.
    pub stride: usize,

    /// Scheduling priority, at least 2.
    pub prio: usize,

    /// Application address space
    pub memory_set: MemorySet,

    /// Parent process of the current process.
    /// Weak will not affect the reference count of the parent
    pub parent: Option<Weak<TaskControlBlock>>,

    /// A vector containing TCBs of all child processes of the current process
    pub children: Vec<Arc<TaskControlBlock>>,

    /// It is set when active exit or execution error occurs
    pub exit_code: i32,
    pub(crate) signals: crate::kernel::signal::Signals,
    pub(crate) files: crate::platform::fs::Files,

    /// Heap bottom
    pub heap_bottom: usize,

    /// Program break
    pub program_brk: usize,
}

impl TaskControlBlockInner {
    /// get the trap context
    pub fn get_trap_cx(&self) -> &'static mut TrapContext {
        self.trap_cx_ppn.get_mut()
    }
    /// get the user token
    pub fn get_user_token(&self) -> usize {
        self.memory_set.token()
    }
    fn get_status(&self) -> TaskStatus {
        self.task_status
    }
    pub fn is_zombie(&self) -> bool {
        self.get_status() == TaskStatus::Zombie
    }
}

impl TaskControlBlock {
    /// Create a new process from ELF and initialize its complete trap context.
    pub fn new(elf_data: &[u8]) -> Self {
        // memory_set with elf program headers/trampoline/trap context/user stack
        let (memory_set, user_sp, entry_point) = MemorySet::from_elf(elf_data);
        let trap_cx_ppn = memory_set
            .translate(VirtAddr::from(TRAP_CONTEXT_BASE).into())
            .unwrap()
            .ppn();
        // alloc a pid and a kernel stack in kernel space
        let pid_handle = pid_alloc();
        let kernel_stack = kstack_alloc();
        let kernel_stack_top = kernel_stack.get_top();
        // push a task context which goes to trap_return to the top of kernel stack
        let (stride, prio) = process::defaults();
        let (base, bottom, brk) = process::image(user_sp as u64);
        let task_control_block = Self {
            pid: pid_handle,
            kernel_stack,
            inner: unsafe {
                UPSafeCell::new(TaskControlBlockInner {
                    trap_cx_ppn,
                    base_size: base as usize,
                    task_cx: TaskContext::goto_trap_return(kernel_stack_top),
                    task_status: TaskStatus::Ready,
                    stride: stride as usize,
                    prio: prio as usize,
                    memory_set,
                    parent: None,
                    children: Vec::new(),
                    exit_code: 0,
                    signals: crate::kernel::signal::Signals::new(),
                    files: crate::platform::fs::Files::standard(),
                    heap_bottom: bottom as usize,
                    program_brk: brk as usize,
                })
            },
        };
        // prepare TrapContext in user space
        let trap_cx = task_control_block.inner_exclusive_access().get_trap_cx();
        *trap_cx = TrapContext::app_init_context(
            entry_point,
            user_sp,
            KERNEL_SPACE.exclusive_access().token(),
            kernel_stack_top,
            trap_handler as *const () as usize,
        );
        task_control_block
    }

    /// Build the replacement off to the side. A failed read or oversized
    /// argv drops only the staged image and leaves the caller untouched.
    pub fn exec<B: crate::hal::argv::Source>(
        &self,
        elf_data: &[u8],
        vector: usize,
        bytes: &B,
    ) -> isize {
        let (memory_set, top, entry_point) = MemorySet::from_elf(elf_data);
        let (ready, argc, argv, sp) = {
            let source = PageTable::from_token(self.get_user_token());
            let target = PageTable::from_token(memory_set.token());
            let Some(mut stack) = StagedStack::new(&target, top) else {
                return -1;
            };
            argv::pack(
                &source,
                bytes,
                &mut stack,
                source.root(),
                vector as u64,
                top as u64,
            )
        };
        if !ready {
            return -1;
        }
        let trap_cx_ppn = memory_set
            .translate(VirtAddr::from(TRAP_CONTEXT_BASE).into())
            .unwrap()
            .ppn();

        // **** access current TCB exclusively
        let mut inner = self.inner_exclusive_access();
        assert_ne!(memory_set.token(), inner.memory_set.token());
        assert_ne!(trap_cx_ppn.0, inner.trap_cx_ppn.0);
        let mut image = Replacement {
            inner: &mut inner,
            memory_set,
            ppn: trap_cx_ppn,
        };
        process::exec(
            &mut image,
            entry_point as u64,
            top as u64,
            sp,
            argc,
            argv,
            riscv::register::sstatus::read().bits() as u64,
            KERNEL_SPACE.exclusive_access().token() as u64,
            self.kernel_stack.get_top() as u64,
            trap_handler as *const () as u64,
        ) as isize
    }

    /// parent process fork the child process
    pub fn fork(self: &Arc<Self>) -> Arc<Self> {
        // ---- access parent PCB exclusively
        let parent_inner = self.inner_exclusive_access();
        // copy user space(include trap context)
        let memory_set = MemorySet::from_existed_user(&parent_inner.memory_set);
        let trap_cx_ppn = memory_set
            .translate(VirtAddr::from(TRAP_CONTEXT_BASE).into())
            .unwrap()
            .ppn();
        // alloc a pid and a kernel stack in kernel space
        let pid_handle = pid_alloc();
        let kernel_stack = kstack_alloc();
        let kernel_stack_top = kernel_stack.get_top();
        let (stride, prio) = process::defaults();
        let task_control_block = Arc::new(TaskControlBlock {
            pid: pid_handle,
            kernel_stack,
            inner: unsafe {
                UPSafeCell::new(TaskControlBlockInner {
                    trap_cx_ppn,
                    base_size: parent_inner.base_size,
                    task_cx: TaskContext::goto_trap_return(kernel_stack_top),
                    task_status: TaskStatus::Ready,
                    stride: stride as usize,
                    prio: prio as usize,
                    memory_set,
                    parent: None,
                    children: Vec::new(),
                    exit_code: 0,
                    signals: parent_inner.signals.fork(),
                    files: parent_inner.files.inherit(),
                    heap_bottom: parent_inner.heap_bottom,
                    program_brk: parent_inner.program_brk,
                })
            },
        });
        // Keep it private until both the Trap frame and the relationship are ready.
        let trap_cx = task_control_block.inner_exclusive_access().get_trap_cx();
        process::fork_frame(trap_cx, kernel_stack_top as u64);
        // return
        task_control_block
        // **** release child PCB
        // ---- release parent PCB
    }

    /// get pid of process
    pub fn getpid(&self) -> usize {
        self.pid.0
    }

    /// change the location of the program break. return None if failed.
    pub fn change_program_brk(&self, size: i32) -> Option<usize> {
        let mut inner = self.inner_exclusive_access();
        let bottom = VirtAddr(inner.heap_bottom);
        let old = inner.program_brk as u64;
        let (valid, requested) = crate::kernel::mm::frames::adjust(
            inner.heap_bottom as u64,
            old,
            size < 0,
            size.unsigned_abs() as u64,
        );
        if !valid {
            return None;
        }
        let end = VirtAddr(requested as usize);
        let success = if size < 0 {
            inner.memory_set.shrink_to(bottom, end)
        } else {
            inner.memory_set.append_to(bottom, end)
        };
        let (stored, reported) = crate::kernel::mm::frames::commit(old, requested, success);
        inner.program_brk = stored as usize;
        success.then_some(reported as usize)
    }
}

#[derive(Copy, Clone, PartialEq)]
/// A zombie is retained solely for its parent.
pub enum TaskStatus {
    /// ready to run
    Ready,
    /// running
    Running,
    /// exited
    Zombie,
}

/// Only the new image's two private U/W pages are exposed to the builder.
/// The caller drops this borrow before publishing the address space.
struct StagedStack<'a>([&'a mut [u8]; 2]);

impl<'a> StagedStack<'a> {
    fn new(table: &'a PageTable, top: usize) -> Option<Self> {
        let low = table
            .translate_user(top.checked_sub(2 * PAGE_SIZE)?, PTEFlags::W)?
            .floor();
        let high = table.translate_user(top - PAGE_SIZE, PTEFlags::W)?.floor();
        if low.0 == high.0 || top % PAGE_SIZE != 0 {
            return None;
        }
        Some(Self([low.get_bytes_array(), high.get_bytes_array()]))
    }
}

impl crate::hal::argv::Stack for StagedStack<'_> {
    fn put(&mut self, offset: u64, value: u8) {
        let i = offset as usize;
        self.0[i / PAGE_SIZE][i % PAGE_SIZE] = value;
    }

    fn pointer(&mut self, offset: u64, value: u64) {
        // The shared contract guarantees an aligned slot entirely in one page.
        let i = offset as usize;
        let start = i % PAGE_SIZE;
        self.0[i / PAGE_SIZE][start..start + 8].copy_from_slice(&value.to_le_bytes());
    }
}

/// While running under the kernel root, build the replacement Trap frame
/// off to the side. Swap under the TCB borrow and retire only the old image.
struct Replacement<'a> {
    inner: &'a mut TaskControlBlockInner,
    memory_set: MemorySet,
    ppn: PhysPageNum,
}

impl crate::hal::process::Exec for Replacement<'_> {
    fn seed(&mut self, frame: TrapContext) {
        *self.ppn.get_mut() = frame;
    }
    fn commit(&mut self, base: u64, bottom: u64, brk: u64) {
        core::mem::swap(&mut self.inner.memory_set, &mut self.memory_set);
        core::mem::swap(&mut self.inner.trap_cx_ppn, &mut self.ppn);
        self.inner.base_size = base as usize;
        self.inner.heap_bottom = bottom as usize;
        self.inner.program_brk = brk as usize;
        self.inner.signals.exec();
    }
    fn retire(&mut self) {
        self.memory_set.recycle_data_pages();
    }
}
