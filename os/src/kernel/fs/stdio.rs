//@ #![dialect(Rust)]
//! Standard input, one event per continuation.
use crate::hal::walk::{PhysMem, UserBytes};
use crate::kernel::mm::walk;

/// A single SBI receive event. Retry in a new kernel continuation when
/// the console has no input. The polling loop need not terminate.
//@ #[total]
pub fn input<P: PhysMem, B: UserBytes, I: crate::hal::Input>(
    mem: &P,
    bytes: &mut B,
    root: u64,
    va: u64,
    source: &mut I,
) -> u64
//@ ensures denied {
//@     (specs.walk.translate (P-PhysMem.words mem.now) root va 4).0 ≡ false →
//@       result ≡ 0xffff_ffff_ffff_ffff × bytes.new ≡ bytes.old × source.new ≡ source.old
//@ }
//@ ensures polled {
//@     (specs.walk.translate (P-PhysMem.words mem.now) root va 4).0 ≡ true →
//@       I-Input.event source.new ≡ 0xffff_ffff_ffff_ffff
//@ }
//@ ensures idle {
//@     (specs.walk.translate (P-PhysMem.words mem.now) root va 4).0 ≡ true →
//@       I-Input.event source.old ≡ 0xffff_ffff_ffff_ffff → result ≡ 0 × bytes.new ≡ bytes.old
//@ }
//@ ensures fixed { B-UserBytes.watch bytes.new ≡ B-UserBytes.watch bytes.old }
//@ ensures stored {
//@     (specs.walk.translate (P-PhysMem.words mem.now) root va 4).0 ≡ true →
//@       I-Input.event source.old < 0xffff_ffff_ffff_ffff → result ≡ 1 ×
//@       B-UserBytes.byte bytes.new ≡ specs.walk.byte_effect
//@         (specs.walk.translate (P-PhysMem.words mem.now) root va 4) true (I-Input.event source.old)
//@         (B-UserBytes.watch bytes.old) (B-UserBytes.byte bytes.old)
//@ }
{
    if !walk::translate_user(mem, root, va, 4).0 {
        return 0xffff_ffff_ffff_ffff;
    }
    let event = source.poll();
    if event == 0xffff_ffff_ffff_ffff {
        return 0;
    }
    walk::access_byte(mem, bytes, root, true, va, event);
    1
}

/// stdin accepts exactly one byte. Other stream directions are rejected.
//@ #[total]
pub fn accepts(stdin: bool, writing: bool, len: u64) -> bool
//@ ensures allowed { (result ≡ true) ↔ ((stdin ≡ true × writing ≡ false × len ≡ 1) ⊎ (stdin ≡ false × writing ≡ true)) }
{
    if stdin {
        !writing && len == 1
    } else {
        writing
    }
}
