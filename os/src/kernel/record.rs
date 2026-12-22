//@ #![dialect(Rust)]
//! RV64 pair records. The output range may straddle nonadjacent pages.
use crate::hal::walk::{PhysMem, UserBytes};
use crate::kernel::mm::walk;

/// Preflight both pages before copying either word. The HAL writes only the
/// selected bytes, so a rejected pipe cannot leave a prefix.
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
