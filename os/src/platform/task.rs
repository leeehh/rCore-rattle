//! One hart, no nested supervisor interrupts. Mutable borrows of global state
//! end *before* changing stacks. The outgoing frame stays on its private stack.

use super::{loader::Images, sync::UPSafeCell, syscall::Syscalls, timer::Timer};
use crate::kernel::{
    boot,
    context::{self, TaskContext},
    dispatch,
    task::{Scheduler, DONE},
    trap::{self, TrapContext},
};
use core::mem::{offset_of, size_of, MaybeUninit};
use riscv::register::sstatus;

core::arch::global_asm!(include_str!("switch.S"));
const _: () = {
    assert!(size_of::<TaskContext>() == 14 * 8);
    assert!(offset_of!(TaskContext, ra) == 0);
    assert!(offset_of!(TaskContext, sp) == 8);
    assert!(offset_of!(TaskContext, s) == 16);
};

unsafe extern "C" {
    static mut user_stacks: [u8; 16 * 4096];
    static mut kernel_stacks: [u8; 16 * 8192];
    fn __restore();
    fn __switch(old: *mut TaskContext, next: *const TaskContext);
}

// SAFETY: only rust_main and trap_handler access these on the boot hart.
// The 52,608-byte accounting table resides in BSS, not a stack temporary.
static TASKS: UPSafeCell<Option<Scheduler>> = unsafe { UPSafeCell::new(None) };
static COUNTS: UPSafeCell<[[u64; 411]; 16]> = unsafe { UPSafeCell::new([[0; 411]; 16]) };
#[no_mangle]
static mut TASK_CONTEXTS: [MaybeUninit<TaskContext>; 16] = [const { MaybeUninit::uninit() }; 16];

fn slot(id: u64) -> *mut TaskContext {
    assert!(id < 16);
    (&raw mut TASK_CONTEXTS)
        .cast::<TaskContext>()
        .wrapping_add(id as usize)
}

pub(crate) fn start(total: u64) -> ! {
    let scheduler = boot::start(&mut Images, &mut Timer, total);
    let users = &raw mut user_stacks as u64;
    let stacks = &raw mut kernel_stacks as u64;
    let status = sstatus::read().bits() as u64;
    assert!(users + 65536 <= stacks && stacks + 131072 <= 0x8040_0000);
    // Initialize every slot as the reference does. Only indices below total
    // can ever be selected. Unused slots have no backing application image.
    for id in 0..16 {
        let (frame, saved) =
            context::initial(id, users, stacks, status, __restore as *const () as u64);
        // SAFETY: the linker reserves each aligned stack and the frame lies
        // in its last 272 bytes. No task is executing yet.
        unsafe {
            (saved.sp as *mut TrapContext).write(frame);
            slot(id).write(saved);
        }
    }
    let first = scheduler.current;
    *TASKS.exclusive_access() = Some(scheduler);
    let mut boot_context = MaybeUninit::uninit();
    // SAFETY: __switch writes all 14 words before using the selected slot.
    unsafe { __switch(boot_context.as_mut_ptr(), slot(first)) };
    unreachable!("boot stack cannot be resumed")
}

/// Return the saving index alongside the committed successor. No borrow
/// of TASKS or COUNTS escapes this call, even when next == previous.
pub(super) fn handle(cx: &mut TrapContext, cause: u64) -> (u64, u8, u64) {
    let mut state = TASKS.exclusive_access();
    let scheduler = state.as_mut().unwrap();
    let previous = scheduler.current;
    let mut counts = COUNTS.exclusive_access();
    let mut requests = Syscalls {
        counts: &mut counts[previous as usize],
    };
    let (action, next) = dispatch::on_trap(scheduler, &mut requests, &mut Timer, cx, cause);
    (previous, action, next)
}

pub(super) fn transfer(previous: u64, next: u64, action: u8, cx: &mut TrapContext) {
    if next == DONE {
        panic!("All applications completed!");
    }
    if next != dispatch::KEEP {
        // SAFETY: no RefMut or borrow into TASK_CONTEXTS is live. Both pointers
        // may coincide. switch.S finishes all saves before its first load.
        unsafe { __switch(slot(previous), slot(next)) };
        // Reached only after this *same* task is selected again. A retiring
        // task cannot reach this continuation. Timer returns keep a0 intact.
        if action == trap::YIELD {
            trap::resume_yield(cx);
        } else {
            assert_eq!(action, trap::TIMER);
        }
    }
}
