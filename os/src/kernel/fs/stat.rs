//@ #![dialect(Rust)]
//! RV64 Stat has two u64s, two u32s and 56 zero bytes.
//! Encode it explicitly so no Rust struct padding ever reaches userspace.
use crate::hal::walk::{Output, PhysMem};
use crate::kernel::fs::inode;

//@ #[total]
pub fn byte(ino: u64, mode: u32, links: u32, index: u64) -> u8
//@ ensures encoding { result ≡ specs.syscall.stat_byte ino mode links index }
{
    if index < 8 {
        0
    } else if index < 16 {
        (ino >> ((index - 8) * 8)) as u8
    } else if index < 20 {
        ((mode as u64) >> ((index - 16) * 8)) as u8
    } else if index < 24 {
        ((links as u64) >> ((index - 20) * 8)) as u8
    } else {
        0
    }
}

/// Emit the complete record or leave the destination untouched.
//@ #[total]
pub fn store<P: PhysMem, O: Output>(mem: &P, out: &mut O, root: u64, va: u64) -> bool
//@ requires empty { O-Output.count out.old ≡ 0 }
//@ ensures ok { (result ≡ true) ↔ (va + 80 < 2 ^ 64 × specs.walk.Accessible 4 (P-PhysMem.words mem.now) root va (va + 80)) }
//@ ensures denied { result ≡ false → out.new ≡ out.old }
//@ ensures written { result ≡ true → O-Output.count out.new ≡ 80 }
//@ ensures fixed { O-Output.watch out.new ≡ O-Output.watch out.old }
//@ ensures destination {
//@     result ≡ true → O-Output.watch out.old < 80 →
//@     specs.walk.translate (P-PhysMem.words mem.now) root (va + O-Output.watch out.old) 4
//@         ≡ (true, O-Output.source out.new)
//@ }
{
    inode::transfer(mem, out, root, va, 80, false, 80, 0).0
}
