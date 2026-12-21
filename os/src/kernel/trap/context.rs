//@ #![dialect(Rust)]
//! Saved RV64 registers, in the order used by __alltraps and __restore.

/// Exactly 34 XLEN-sized slots. The assembly skips x0 and tp (x4),
/// but their slots remain part of the frame. The named fields mark
/// the stack pointer and syscall registers.
#[repr(C)]
pub struct TrapContext {
    pub x0_x1: [u64; 2],
    pub sp: u64,
    pub x3_x9: [u64; 7],
    pub a0: u64,
    pub a1: u64,
    pub a2: u64,
    pub a3_a6: [u64; 4],
    pub a7: u64,
    pub x18_x31: [u64; 14],
    pub sstatus: u64,
    pub sepc: u64,
}

impl TrapContext {
    /// Set x2 to the user stack pointer and clear the other register slots.
    //@ #[total]
    pub fn app_init_context(entry: u64, sp: u64, status: u64) -> Self
//@ ensures user { result.sstatus ≡ bit_and status 0xffff_ffff_ffff_feff }
    //@ ensures privilege { bit_and result.sstatus 0x100 ≡ 0 }
    //@ ensures start { result.sepc ≡ entry × result.sp ≡ sp }
    //@ ensures args { result.a0 ≡ 0 × result.a1 ≡ 0 × result.a2 ≡ 0 × result.a7 ≡ 0 }
    //@ ensures zero {
    //@     result.x0_x1 ≡ specs.syscall.zeros 2 × result.x3_x9 ≡ specs.syscall.zeros 7 ×
    //@     result.a3_a6 ≡ specs.syscall.zeros 4 × result.x18_x31 ≡ specs.syscall.zeros 14
    //@ }
    {
        Self {
            x0_x1: [0; 2],
            sp,
            x3_x9: [0; 7],
            a0: 0,
            a1: 0,
            a2: 0,
            a3_a6: [0; 4],
            a7: 0,
            x18_x31: [0; 14],
            // Clear SPP so sret selects U-mode.
            sstatus: status & !0x100,
            sepc: entry,
        }
    }
}
