//! Trap handling functionality
//!
//! User traps enter the shared `__alltraps` trampoline. In the kernel
//! [`init()`] and the Rust handler use `__trap_from_kernel` instead. The
//! assembly language code does just enough work restore the kernel space
//! context, ensuring that Rust code safely runs, and transfers control to
//! [`trap_handler()`].
//!
//! It then calls different functionality based on what exactly the exception
//! was. For example, timer interrupts trigger task preemption, and syscalls go
//! to [`syscall()`].

mod context;

use crate::kernel::trap;
use crate::platform::config::{TRAMPOLINE, TRAP_CONTEXT_BASE};
use crate::platform::syscall::syscall;
use crate::platform::task::{
    checked_return_token, current_trap_cx, exit_current_and_run_next, suspend_current_and_run_next,
};
use crate::platform::timer::set_next_trigger;
use core::arch::{asm, global_asm};
use riscv::register::{mtvec::TrapMode, scause, stval, stvec};

global_asm!(include_str!("trap.S"));

/// Initialize trap handling
pub fn init() {
    set_kernel_trap_entry();
}

fn set_kernel_trap_entry() {
    extern "C" {
        fn __trap_from_kernel();
    }
    unsafe {
        stvec::write(__trap_from_kernel as *const () as usize, TrapMode::Direct);
    }
}

fn set_user_trap_entry() {
    unsafe {
        stvec::write(TRAMPOLINE as usize, TrapMode::Direct);
    }
}

/// trap handler
#[no_mangle]
pub fn trap_handler() -> ! {
    set_kernel_trap_entry();
    let cx = current_trap_cx();
    let scause = scause::read(); // get trap cause
    let stval = stval::read(); // get extra value

    match trap::dispatch(cx, scause.bits() as u64) {
        trap::ECALL => {
            // Do not retain the frame borrow over a yield or exit.
            let id = cx.a7 as usize;
            let (a0, a1, a2, a3) = trap::arguments(cx);
            let args = [a0 as usize, a1 as usize, a2 as usize, a3 as usize];
            let result = syscall(id, args);
            trap::return_value(current_trap_cx(), result as u64);
        }
        trap::FAULT => {
            println!("[kernel] trap_handler:  {:?} in application, bad addr = {:#x}, bad instruction = {:#x}, kernel killed it.",
                scause.cause(), stval, cx.sepc);
            exit_current_and_run_next(-2);
        }
        trap::ILLEGAL => {
            println!("[kernel] IllegalInstruction in application, kernel killed it.");
            exit_current_and_run_next(-3);
        }
        trap::TIMER => {
            set_next_trigger();
            suspend_current_and_run_next();
        }
        _ => panic!(
            "Unsupported trap {:?}, stval = {:#x}!",
            scause.cause(),
            stval
        ),
    }
    trap_return();
}

#[no_mangle]
/// return to user space
/// set the new addr of __restore asm function in TRAMPOLINE page,
/// set the reg a0 = trap_cx_ptr, reg a1 = user satp token,
/// finally, jump to new addr of __restore asm function
pub fn trap_return() -> ! {
    extern "C" {
        fn __alltraps();
        fn __restore();
    }
    // Keep the kernel trap vector while checking the two roots. A failed
    // mapping must stop here, before the first instruction on the bridge.
    let user_satp = checked_return_token(
        riscv::register::satp::read().bits() as u64,
        trap_handler as *const () as u64,
        (__alltraps as *const () as u64) >> 12,
    );
    let trap_cx_ptr = TRAP_CONTEXT_BASE;
    set_user_trap_entry();
    let restore_va =
        __restore as *const () as usize - __alltraps as *const () as usize + TRAMPOLINE;
    // trace!("[kernel] trap_return: ..before return");
    unsafe {
        asm!(
            "fence.i",
            "jr {restore_va}",         // jump to new addr of __restore asm function
            restore_va = in(reg) restore_va,
            in("a0") trap_cx_ptr,      // a0 = virt addr of Trap Context
            in("a1") user_satp,        // a1 = user satp token
            options(noreturn)
        );
    }
}

#[no_mangle]
/// Report a kernel-mode trap and panic.
pub fn trap_from_kernel() -> ! {
    use riscv::register::sepc;
    trace!("stval = {:#x}, sepc = {:#x}", stval::read(), sepc::read());
    panic!("a trap {:?} from kernel!", scause::read().cause());
}

pub use context::TrapContext;
