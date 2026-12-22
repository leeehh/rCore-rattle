//@ #![dialect(Rust)]
//! Saved RV64 registers, in the order used by __alltraps and __restore.

/// Exactly 37 XLEN-sized slots. The assembly skips x0 and tp (x4),
/// but their slots remain part of the frame. The named fields mark
/// the stack pointer and syscall registers.
#[repr(C)]
pub struct TrapContext {
    /// Reserved x0 and saved ra.
    pub x0_x1: [u64; 2],
    /// Saved stack pointer.
    pub sp: u64,
    /// gp through s1, including the unused tp slot.
    pub x3_x9: [u64; 7],
    /// First argument and syscall result.
    pub a0: u64,
    /// Second argument.
    pub a1: u64,
    /// Third argument.
    pub a2: u64,
    /// Fourth argument, used by linkat.
    pub a3: u64,
    /// Registers a4 to a6.
    pub a4_a6: [u64; 3],
    /// System call number.
    pub a7: u64,
    /// s2 through t6.
    pub x18_x31: [u64; 14],
    /// Saved supervisor status.
    pub sstatus: u64,
    /// User continuation PC.
    pub sepc: u64,
    /// Token used to re-enter the kernel.
    pub kernel_satp: u64,
    /// Top of the private kernel stack.
    pub kernel_sp: u64,
    /// Virtual address of the kernel trap handler.
    pub trap_handler: u64,
}

impl TrapContext {
    /// Set x2 to the user stack pointer and clear the other register slots.
    //@ #[total]
    pub fn initial(
        entry: u64,
        sp: u64,
        status: u64,
        kernel_satp: u64,
        kernel_sp: u64,
        trap_handler: u64,
    ) -> Self
//@ ensures metadata {
    //@     result.kernel_satp ≡ kernel_satp × result.kernel_sp ≡ kernel_sp × result.trap_handler ≡ trap_handler
    //@ }
    //@ ensures user { result.sstatus ≡ bit_and status 0xffff_ffff_ffff_feff }
    //@ ensures privilege { bit_and result.sstatus 0x100 ≡ 0 }
    //@ ensures start { result.sepc ≡ entry × result.sp ≡ sp }
    //@ ensures args { result.a0 ≡ 0 × result.a1 ≡ 0 × result.a2 ≡ 0 × result.a7 ≡ 0 }
    //@ ensures zero {
    //@     result.x0_x1 ≡ specs.hart.zeros 2 × result.x3_x9 ≡ specs.hart.zeros 7 ×
    //@     result.a3 ≡ 0 × result.a4_a6 ≡ specs.hart.zeros 3 × result.x18_x31 ≡ specs.hart.zeros 14
    //@ }
    {
        Self {
            x0_x1: [0; 2],
            sp,
            x3_x9: [0; 7],
            a0: 0,
            a1: 0,
            a2: 0,
            a3: 0,
            a4_a6: [0; 3],
            a7: 0,
            x18_x31: [0; 14],
            // Clear SPP so sret selects U-mode.
            sstatus: status & !0x100,
            sepc: entry,
            kernel_satp,
            kernel_sp,
            trap_handler,
        }
    }
}

pub const ECALL: u8 = 1;
pub const FAULT: u8 = 2;
pub const ILLEGAL: u8 = 3;
pub const TIMER: u8 = 4;
pub const UNSUPPORTED: u8 = 5;

/// Use the entire scause. A load fault (5) and the supervisor timer
/// interrupt (top bit set, code 5) have different effects.
//@ #[total]
pub fn classify(cause: u64) -> u8
//@ ensures choice { result ≡ specs.hart.action cause }
{
    match cause {
        8 => ECALL,
        1 | 5 | 7 | 12 | 13 | 15 => FAULT,
        2 => ILLEGAL,
        0x8000_0000_0000_0005 => TIMER,
        _ => UNSUPPORTED,
    }
}

/// ECALL is never compressed. Only this trap advances the saved PC.
//@ #[total]
pub fn dispatch(cx: &mut TrapContext, cause: u64) -> u8
//@ requires pc { cause ≡ 8 → cx.old.sepc + 4 < 2 ^ 64 }
//@ ensures selected { result ≡ specs.hart.action cause }
//@ ensures frame { cx.new ≡ specs.hart.handled cx.old cause }
{
    let action = classify(cause);
    if action == ECALL {
        cx.sepc += 4;
    }
    action
}

//@ #[total]
pub fn return_value(cx: &mut TrapContext, value: u64)
//@ ensures frame { cx.new ≡ specs.hart.replied cx.old value }
{
    cx.a0 = value;
}

use crate::hal::walk::PhysMem;
use crate::kernel::context;
use crate::kernel::mm::walk;

/// Check a single reserved leaf in the root supplied by a satp token.
//@ #[total]
fn reserved<P: PhysMem>(mem: &P, token: u64, va: u64, page: u64, flags: u64) -> bool
//@ ensures exact {
//@     (result ≡ true) ↔ (specs.switch.MatchPte (P-PhysMem.words mem.now) token va page flags)
//@ }
{
    let p = walk::lookup(mem, token & 0xfff_ffff_ffff, va);
    p.0 && p.1 < 0x40_0000_0000_0000 && walk::ppn(p.1) == page && p.1 & 31 == flags
}

/// Verify the actual two-root handoff before switching stvec and jumping
/// to __restore. The TCB carries the backing PPN of its private Trap page.
//@ #[total]
pub fn return_mappings<P: PhysMem>(
    mem: &P,
    user: u64,
    kernel: u64,
    page: u64,
    bridge: u64,
) -> bool
//@ ensures protected {
//@     (result ≡ true) ↔ (specs.switch.Gate (P-PhysMem.words mem.now) user kernel page bridge)
//@ }
{
    let mode = 0x8000_0000_0000_0000;
    user != kernel
        && user == mode + (user & 0xfff_ffff_ffff)
        && kernel == mode + (kernel & 0xfff_ffff_ffff)
        && reserved(mem, user, 0xffff_ffff_ffff_e000, page, 7)
        && reserved(mem, user, 0xffff_ffff_ffff_f000, bridge, 11)
        && reserved(mem, kernel, 0xffff_ffff_ffff_f000, bridge, 11)
}

/// Check the three words that __alltraps consumes to re-enter the kernel.
//@ #[total]
pub fn metadata(cx: &TrapContext, id: u64, kernel: u64, handler: u64) -> bool
//@ requires slot { id < 3947580 }
//@ ensures observed {
//@     (result ≡ true) ↔ (cx.now.kernel_satp ≡ kernel × cx.now.trap_handler ≡ handler
//@                       × cx.now.kernel_sp + id * 69632 ≡ 0xffff_ffff_ffff_f000)
//@ }
{
    cx.kernel_satp == kernel && cx.trap_handler == handler && cx.kernel_sp == context::stack_top(id)
}

/// linkat passes its second pathname in a3. Copy all arguments before
/// dispatch, since the handler can switch stacks or replace this image.
//@ #[total]
pub fn arguments(cx: &TrapContext) -> (u64, u64, u64, u64)
//@ ensures abi { result ≡ (cx.now.a0, cx.now.a1, cx.now.a2, cx.now.a3) }
{
    (cx.a0, cx.a1, cx.a2, cx.a3)
}

/// Copy every slot, including the two skipped by the assembly prologue.
//@ #[total]
pub fn copy_frame(src: &TrapContext, dst: &mut TrapContext)
//@ ensures exact { dst.new ≡ src.now }
{
    dst.x0_x1 = src.x0_x1;
    dst.sp = src.sp;
    dst.x3_x9 = src.x3_x9;
    dst.a0 = src.a0;
    dst.a1 = src.a1;
    dst.a2 = src.a2;
    dst.a3 = src.a3;
    dst.a4_a6 = src.a4_a6;
    dst.a7 = src.a7;
    dst.x18_x31 = src.x18_x31;
    dst.sstatus = src.sstatus;
    dst.sepc = src.sepc;
    dst.kernel_satp = src.kernel_satp;
    dst.kernel_sp = src.kernel_sp;
    dst.trap_handler = src.trap_handler;
}
