//! Implementation of  [`ProcessControlBlock`]

use super::id::RecycleAllocator;
use super::manager::insert_into_pid2process;
use super::TaskControlBlock;
use super::{add_task, SignalFlags};
use super::{pid_alloc, PidHandle};
use crate::kernel::{argv, process};
use crate::platform::config::{PAGE_SIZE, TRAP_CONTEXT_BASE, USER_STACK_SIZE};
use crate::platform::fs::Files;
use crate::platform::mm::{MemorySet, PTEFlags, PageTable, PhysPageNum, VirtAddr, KERNEL_SPACE};
use crate::platform::sync::{Condvar, DeadlockDetector, Mutex, Semaphore, UPSafeCell};
use crate::platform::trap::{trap_handler, TrapContext};
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::cell::RefMut;

/// Process Control Block
pub struct ProcessControlBlock {
    /// immutable
    pub pid: PidHandle,
    /// mutable
    inner: UPSafeCell<ProcessControlBlockInner>,
}

/// Inner of Process Control Block
pub struct ProcessControlBlockInner {
    /// is zombie?
    pub is_zombie: bool,
    /// memory set(address space)
    pub memory_set: MemorySet,
    /// parent process
    pub parent: Option<Weak<ProcessControlBlock>>,
    /// children process
    pub children: Vec<Arc<ProcessControlBlock>>,
    /// exit code
    pub exit_code: i32,
    /// file descriptor table
    pub(crate) files: Files,
    /// signal flags
    pub signals: SignalFlags,
    /// tasks(also known as threads)
    pub tasks: Vec<Option<Arc<TaskControlBlock>>>,
    /// task resource allocator
    pub task_res_allocator: RecycleAllocator,
    /// mutex list
    pub mutex_list: Vec<Option<Arc<dyn Mutex>>>,
    /// semaphore list
    pub semaphore_list: Vec<Option<Arc<Semaphore>>>,
    /// condvar list
    pub condvar_list: Vec<Option<Arc<Condvar>>>,
    /// Mutex deadlock detector.
    pub mutex_detector: Arc<UPSafeCell<DeadlockDetector>>,
    /// Semaphore deadlock detector.
    pub semaphore_detector: Arc<UPSafeCell<DeadlockDetector>>,
}

impl ProcessControlBlockInner {
    #[allow(unused)]
    /// get the address of app's page table
    pub fn get_user_token(&self) -> usize {
        self.memory_set.token()
    }
    /// allocate a new task id
    pub fn alloc_tid(&mut self) -> usize {
        self.task_res_allocator.alloc()
    }
    /// deallocate a task id
    pub fn dealloc_tid(&mut self, tid: usize) {
        self.mutex_detector.exclusive_access().remove_thread(tid);
        self.semaphore_detector
            .exclusive_access()
            .remove_thread(tid);
        self.task_res_allocator.dealloc(tid)
    }
    /// the count of tasks(threads) in this process
    pub fn thread_count(&self) -> usize {
        self.tasks.len()
    }
    /// get a task with tid in this process
    pub fn get_task(&self, tid: usize) -> Arc<TaskControlBlock> {
        self.tasks[tid].as_ref().unwrap().clone()
    }
}

impl ProcessControlBlock {
    /// inner_exclusive_access
    pub fn inner_exclusive_access(&self) -> RefMut<'_, ProcessControlBlockInner> {
        self.inner.exclusive_access()
    }
    /// new process from elf file
    pub fn new(elf_data: &[u8]) -> Arc<Self> {
        trace!("kernel: ProcessControlBlock::new");
        // memory_set with elf program headers/trampoline/trap context/user stack
        let (memory_set, top, entry_point) = MemorySet::from_elf(elf_data);
        // allocate a pid
        let pid_handle = pid_alloc();
        let process = Arc::new(Self {
            pid: pid_handle,
            inner: unsafe {
                UPSafeCell::new(ProcessControlBlockInner {
                    is_zombie: false,
                    memory_set,
                    parent: None,
                    children: Vec::new(),
                    exit_code: 0,
                    files: Files::standard(),
                    signals: SignalFlags::empty(),
                    tasks: Vec::new(),
                    task_res_allocator: RecycleAllocator::new(),
                    mutex_list: Vec::new(),
                    semaphore_list: Vec::new(),
                    condvar_list: Vec::new(),
                    mutex_detector: Arc::new(UPSafeCell::new(DeadlockDetector::default())),
                    semaphore_detector: Arc::new(UPSafeCell::new(DeadlockDetector::default())),
                })
            },
        });
        // create a main thread, we should allocate ustack and trap_cx here
        let task = Arc::new(TaskControlBlock::new(
            Arc::clone(&process),
            top - USER_STACK_SIZE,
            false,
        ));
        // prepare trap_cx of main thread
        let task_inner = task.inner_exclusive_access();
        let trap_cx = task_inner.get_trap_cx();
        let ustack_top = task_inner.res.as_ref().unwrap().ustack_top();
        let kstack_top = task.kstack.get_top();
        drop(task_inner);
        *trap_cx = TrapContext::app_init_context(
            entry_point,
            ustack_top,
            0,
            KERNEL_SPACE.exclusive_access().token(),
            kstack_top,
            trap_handler as *const () as usize,
        );
        // add main thread to the process
        let mut process_inner = process.inner_exclusive_access();
        process_inner.tasks.push(Some(Arc::clone(&task)));
        drop(process_inner);
        insert_into_pid2process(process.getpid(), Arc::clone(&process));
        // add main thread to scheduler
        add_task(task);
        process
    }

    /// Build the replacement off to the side. A failed read or oversized
    /// argv drops only the staged image and leaves the caller untouched.
    pub fn exec<B: crate::hal::argv::Source>(
        &self,
        elf_data: &[u8],
        vector: usize,
        bytes: &B,
    ) -> isize {
        assert_eq!(self.inner_exclusive_access().thread_count(), 1);
        let (memory_set, top, entry_point) = MemorySet::from_elf(elf_data);
        let (ready, argc, argv, sp) = {
            let source = PageTable::from_token(self.inner_exclusive_access().get_user_token());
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
        let task = inner.get_task(0);
        let mut thread = task.inner_exclusive_access();
        assert_ne!(trap_cx_ppn.0, thread.trap_cx_ppn.0);
        let mut image = Replacement {
            inner: &mut inner,
            thread: &mut thread,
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
            task.kstack.get_top() as u64,
            trap_handler as *const () as u64,
        ) as isize
    }

    /// Only support processes with a single thread.
    pub fn fork(self: &Arc<Self>) -> Arc<Self> {
        trace!("kernel: fork");
        let mut parent = self.inner_exclusive_access();
        assert_eq!(parent.thread_count(), 1);
        // clone parent's memory_set completely including trampoline/ustacks/trap_cxs
        let memory_set = MemorySet::from_existed_user(&parent.memory_set);
        // alloc a pid
        let pid = pid_alloc();
        // create child process pcb
        let child = Arc::new(Self {
            pid,
            inner: unsafe {
                UPSafeCell::new(ProcessControlBlockInner {
                    is_zombie: false,
                    memory_set,
                    parent: Some(Arc::downgrade(self)),
                    children: Vec::new(),
                    exit_code: 0,
                    files: parent.files.inherit(),
                    signals: SignalFlags::empty(),
                    tasks: Vec::new(),
                    task_res_allocator: RecycleAllocator::new(),
                    mutex_list: Vec::new(),
                    semaphore_list: Vec::new(),
                    condvar_list: Vec::new(),
                    mutex_detector: Arc::new(UPSafeCell::new(DeadlockDetector::default())),
                    semaphore_detector: Arc::new(UPSafeCell::new(DeadlockDetector::default())),
                })
            },
        });
        // add child

        // create main thread of child process
        let task = Arc::new(TaskControlBlock::new(
            Arc::clone(&child),
            parent
                .get_task(0)
                .inner_exclusive_access()
                .res
                .as_ref()
                .unwrap()
                .ustack_base(),
            // here we do not allocate trap_cx or ustack again
            // but mention that we allocate a new kstack here
            false,
        ));
        // attach task to child process
        let mut child_inner = child.inner_exclusive_access();
        child_inner.tasks.push(Some(Arc::clone(&task)));
        drop(child_inner);
        // modify kstack_top in trap_cx of this thread
        let task_inner = task.inner_exclusive_access();
        let trap_cx = task_inner.get_trap_cx();
        process::fork_frame(trap_cx, task.kstack.get_top() as u64);
        drop(task_inner);
        struct Pending<'a>(
            &'a mut ProcessControlBlockInner,
            Arc<ProcessControlBlock>,
            Arc<TaskControlBlock>,
        );
        impl crate::hal::process::Publication for Pending<'_> {
            fn link(&mut self) {
                self.0.children.push(self.1.clone());
            }
            fn enqueue(&mut self) {
                insert_into_pid2process(self.1.getpid(), self.1.clone());
                add_task(self.2.clone());
            }
        }
        process::publish(&mut Pending(&mut parent, child.clone(), task));
        child
    }
    /// get pid
    pub fn getpid(&self) -> usize {
        self.pid.0
    }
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
    inner: &'a mut ProcessControlBlockInner,
    thread: &'a mut super::task::TaskControlBlockInner,
    memory_set: MemorySet,
    ppn: PhysPageNum,
}

impl crate::hal::process::Exec for Replacement<'_> {
    fn seed(&mut self, frame: TrapContext) {
        *self.ppn.get_mut() = frame;
    }
    fn commit(&mut self, base: u64, _bottom: u64, _brk: u64) {
        core::mem::swap(&mut self.inner.memory_set, &mut self.memory_set);
        core::mem::swap(&mut self.thread.trap_cx_ppn, &mut self.ppn);
        self.thread.res.as_mut().unwrap().ustack_base = base as usize - USER_STACK_SIZE;
    }
    fn retire(&mut self) {
        self.memory_set.recycle_data_pages();
    }
}
