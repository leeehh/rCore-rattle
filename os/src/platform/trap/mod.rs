//! Assembly entry, CSR access and realization of the shared trap decision.

use super::{batch, syscall::Syscalls};
use crate::kernel::{
    batch::{RUNNING, WAITING},
    trap::{self, TrapContext},
};
use core::mem::{offset_of, size_of};
use riscv::register::{mtvec::TrapMode, scause, stval, stvec};

core::arch::global_asm!(include_str!("trap.S"));

// Keep the Rust layout coupled to the offsets in trap.S.
const _: () = {
    assert!(size_of::<TrapContext>() == 34 * 8);
    assert!(offset_of!(TrapContext, sp) == 2 * 8);
    assert!(offset_of!(TrapContext, a0) == 10 * 8);
    assert!(offset_of!(TrapContext, a1) == 11 * 8);
    assert!(offset_of!(TrapContext, a2) == 12 * 8);
    assert!(offset_of!(TrapContext, a7) == 17 * 8);
    assert!(offset_of!(TrapContext, sstatus) == 32 * 8);
    assert!(offset_of!(TrapContext, sepc) == 33 * 8);
};

pub(super) fn init() {
    unsafe extern "C" {
        fn __alltraps();
    }
    // SAFETY: __alltraps is four-byte aligned and uses the stack set by __restore.
    unsafe { stvec::write(__alltraps as *const () as usize, TrapMode::Direct) };
}

#[no_mangle]
extern "C" fn trap_handler(cx: &mut TrapContext) -> &mut TrapContext {
    let cause = scause::read();
    let value = stval::read();
    let (action, phase) = {
        let mut current = batch::CURRENT.exclusive_access();
        let batch = current.as_mut().unwrap();
        let action = batch.on_trap(&mut Syscalls, cx, cause.bits() as u64);
        (action, batch.phase)
    };

    match phase {
        RUNNING => {}
        WAITING => {
            match action {
                trap::STORE => println!("[kernel] PageFault in application, kernel killed it."),
                trap::ILLEGAL => {
                    println!("[kernel] IllegalInstruction in application, kernel killed it.")
                }
                trap::EXIT => {}
                _ => unreachable!(),
            }
            // __restore will return to the *new* context, using the same slot.
            *cx = batch::next_frame();
        }
        _ => match action {
            trap::UNKNOWN_SYSCALL => panic!("Unsupported syscall_id: {}", cx.a7),
            trap::BAD_FD => panic!("Unsupported fd in sys_write!"),
            _ => panic!(
                "Unsupported trap {:?}, stval = {:#x}!",
                cause.cause(),
                value
            ),
        },
    }
    cx
}
