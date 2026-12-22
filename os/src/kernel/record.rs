//@ #![dialect(Rust)]
//! RV64 pair records. The output range may straddle nonadjacent pages.
use crate::hal::walk::{PhysMem, UserBytes};
use crate::kernel::mm::walk;

/// Preflight both pages before copying either word. The HAL writes only the
/// selected bytes, so a rejected pipe or sigaction cannot leave a prefix.
//@ #[total]
pub fn store<P: PhysMem, B: UserBytes>(
    mem: &P,
    bytes: &mut B,
    root: u64,
    va: u64,
    first: u64,
    second: u64,
) -> bool
//@ ensures accepted { result ≡ (specs.walk.plan (P-PhysMem.words mem.now) root va 16).0 }
//@ ensures fixed { B-UserBytes.watch bytes.new ≡ B-UserBytes.watch bytes.old }
//@ ensures effect {
//@     B-UserBytes.byte bytes.new ≡ specs.walk.store_pair (specs.walk.plan (P-PhysMem.words mem.now) root va 16)
//@         first second (B-UserBytes.watch bytes.old) (B-UserBytes.byte bytes.old)
//@ }
//@ ensures rejected { result ≡ false → bytes.new ≡ bytes.old }
{
    let p = walk::write_plan(mem, root, va, 16);
    if !p.0 {
        return false;
    }
    bytes.copy_le(p.1, 0, p.2, first, second);
    if p.2 < 16 {
        bytes.copy_le(p.3, p.2, 16 - p.2, first, second);
    }
    true
}

use crate::hal::argv::Source;
use crate::kernel::{argv, signal};

/// Exchange a SignalAction with user space. Source is a view of the initial
/// memory. Snapshot both words before writing, including for overlapping
/// records. Only the low 32 bits of the second word are part of the ABI.
//@ #[total]
pub fn exchange<P: PhysMem, S: Source, B: UserBytes>(
    mem: &P,
    input: &S,
    output: &mut B,
    actions: &mut signal::Signals,
    root: u64,
    number: u64,
    src: u64,
    dst: u64,
) -> bool
//@ ensures accepted {
//@     (result ≡ true) ↔ (number < 32 × number ≢ 9 × number ≢ 19 × 0 < src × 0 < dst
//@       × src + 16 < 2 ^ 64
//@       × specs.walk.Readable (P-PhysMem.words mem.now) root src (src + 8)
//@       × specs.walk.Readable (P-PhysMem.words mem.now) root (src + 8) (src + 16)
//@       × (specs.walk.plan (P-PhysMem.words mem.now) root dst 16).0 ≡ true)
//@ }
//@ ensures denied { result ≡ false → actions.new ≡ actions.old × output.new ≡ output.old }
//@ ensures installed {
//@     result ≡ true → actions.new ≡ specs.signal.install actions.old number
//@         (specs.argv.word (P-PhysMem.words mem.now) root src (S-Source.ram input.now))
//@         (specs.argv.word (P-PhysMem.words mem.now) root (src + 8) (S-Source.ram input.now) % (2 ^ 32))
//@ }
//@ ensures fixed { B-UserBytes.watch output.new ≡ B-UserBytes.watch output.old }
//@ ensures copied {
//@     result ≡ true → B-UserBytes.byte output.new ≡ specs.walk.store_pair
//@         (specs.walk.plan (P-PhysMem.words mem.now) root dst 16)
//@         (specs.signal.entry actions.old.handlers number) (specs.signal.entry actions.old.masks number)
//@         (B-UserBytes.watch output.old) (B-UserBytes.byte output.old)
//@ }
{
    if !signal::valid_action(number) || src == 0 || dst == 0 || src > 0xffff_ffff_ffff_ffef {
        return false;
    }
    let handler = argv::word(mem, input, root, src);
    if !handler.0 {
        return false;
    }
    let mask = argv::word(mem, input, root, src + 8);
    if !mask.0 {
        return false;
    }
    let old = actions.action(number);
    if !store(mem, output, root, dst, old.0, old.1 as u64) {
        return false;
    }
    actions.install(number, handler.1, (mask.1 % 4_294_967_296) as u32);
    true
}
