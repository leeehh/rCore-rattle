mod context;

use crate::platform::config::TRAMPOLINE;
use crate::hal::trap::{Interrupts, UserFrame};
use crate::kernel::{syscall as abi, trap as policy};
use crate::platform::syscall::syscall;
use crate::platform::task::{
    SignalFlags, check_signals_of_current, current_add_signal, current_trap_cx,
    current_trap_cx_user_va, current_user_token, exit_current_and_run_next,
    suspend_current_and_run_next,
};
use crate::platform::timer::{check_timer, set_next_trigger};
use core::arch::{asm, global_asm};
use riscv::register::{mtvec::TrapMode, scause, sie, sscratch, sstatus, stval, stvec};

global_asm!(include_str!("trap.S"));

pub fn init() {
    set_kernel_trap_entry();
}

fn set_kernel_trap_entry() {
    unsafe extern "C" {
        unsafe fn __alltraps();
        unsafe fn __alltraps_k();
    }
    let __alltraps_k_va =
        linker_symbol_addr!(__alltraps_k) - linker_symbol_addr!(__alltraps) + TRAMPOLINE;
    unsafe {
        stvec::write(stvec::Stvec::new(__alltraps_k_va, TrapMode::Direct));
        sscratch::write(linker_symbol_addr!(trap_from_kernel));
    }
}

fn set_user_trap_entry() {
    unsafe {
        stvec::write(stvec::Stvec::new(TRAMPOLINE as usize, TrapMode::Direct));
    }
}

pub fn enable_timer_interrupt() {
    unsafe {
        sie::set_stimer();
    }
}

fn enable_supervisor_interrupt() {
    unsafe {
        sstatus::set_sie();
    }
}

fn disable_supervisor_interrupt() {
    unsafe {
        sstatus::clear_sie();
    }
}

struct RvInterrupts;

impl Interrupts for RvInterrupts {
    fn rearm(&mut self) {
        set_next_trigger();
    }

    fn wake_expired(&mut self) {
        check_timer();
    }

    fn preempt(&mut self) {
        suspend_current_and_run_next();
    }

    fn external(&mut self) {
        crate::platform::board::irq_handler();
    }
}

impl UserFrame for TrapContext {
    fn read_reg(&self, slot: usize) -> usize {
        self.x[slot]
    }

    fn read_pc(&self) -> u64 {
        self.sepc as u64
    }

    fn write_pc(&mut self, value: u64) {
        self.sepc = value as usize;
    }
}

#[unsafe(no_mangle)]
pub fn trap_handler() -> ! {
    set_kernel_trap_entry();
    let scause = scause::read();
    let stval = stval::read();
    match policy::dispatch(&mut RvInterrupts, scause.bits() as u64, false) {
        policy::ECALL => {
            let (id, args) = abi::prepare(current_trap_cx());
            enable_supervisor_interrupt();
            let result = syscall(id, args);
            // exec may have replaced the original trap frame.
            current_trap_cx().x[10] = result as usize;
        }
        policy::FAULT => current_add_signal(SignalFlags::SIGSEGV),
        policy::ILLEGAL => current_add_signal(SignalFlags::SIGILL),
        policy::TIMER | policy::EXTERNAL => {}
        _ => panic!(
            "Unsupported trap {:?}, stval = {:#x}!",
            scause.cause(),
            stval
        ),
    }
    // check signals
    if let Some((errno, msg)) = check_signals_of_current() {
        println!("[kernel] {}", msg);
        exit_current_and_run_next(errno);
    }
    trap_return();
}

#[unsafe(no_mangle)]
/// set the new addr of __restore asm function in TRAMPOLINE page,
/// set the reg a0 = trap_cx_ptr, reg a1 = phy addr of usr page table,
/// finally, jump to new addr of __restore asm function
pub fn trap_return() -> ! {
    disable_supervisor_interrupt();
    set_user_trap_entry();
    let trap_cx_user_va = current_trap_cx_user_va();
    let user_satp = current_user_token();
    unsafe extern "C" {
        unsafe fn __alltraps();
        unsafe fn __restore();
    }
    let restore_va = linker_symbol_addr!(__restore) - linker_symbol_addr!(__alltraps) + TRAMPOLINE;
    //println!("before return");
    unsafe {
        asm!(
            "fence.i",
            "jr {restore_va}",
            restore_va = in(reg) restore_va,
            in("a0") trap_cx_user_va,
            in("a1") user_satp,
            options(noreturn)
        );
    }
}

// __alltraps_k reserves only 34 words and leaves x0, sp and tp unsaved.
// The incoming a0 is a raw stack address, not a complete user TrapContext.
#[unsafe(no_mangle)]
pub extern "C" fn trap_from_kernel(_frame: *const usize) {
    let scause = scause::read();
    let stval = stval::read();
    match policy::dispatch(&mut RvInterrupts, scause.bits() as u64, true) {
        policy::TIMER | policy::EXTERNAL => {}
        _ => panic!(
            "Unsupported trap from kernel: {:?}, stval = {:#x}!",
            scause.cause(),
            stval
        ),
    }
}

pub use context::TrapContext;
