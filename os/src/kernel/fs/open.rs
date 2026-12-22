//@ #![dialect(Rust)]
//! Path extraction and root-directory open semantics.
use crate::hal::{fs::Path, walk::PhysMem};
use crate::kernel::mm::walk;

/// Return the byte length, or zero if no nonempty terminated path was copied.
/// Name validation in easy-fs also applies to names created by the host packer.
//@ #[total]
pub fn path<P: PhysMem, N: Path>(mem: &P, name: &mut N, root: u64, start: u64) -> u64
//@ ensures bound { result ≤ 27 }
//@ ensures stable { N-Path.ram name.new ≡ N-Path.ram name.old }
//@ ensures bytes {
//@     0 < result → specs.syscall.Prefix (P-PhysMem.words mem.now) (N-Path.ram name.old) (N-Path.file name.new) root start result
//@ }
//@ ensures nul {
//@     0 < result → start + result < 2 ^ 64 × (specs.walk.translate (P-PhysMem.words mem.now) root (start + result) 2).0 ≡ true
//@     × N-Path.ram name.old (specs.walk.translate (P-PhysMem.words mem.now) root (start + result) 2).1 ≡ 0
//@ }
{
    let mut i = 0u64;
    while i < 28 {
        if start > 0xffff_ffff_ffff_ffff - i {
            return 0;
        }
        let pa = walk::translate_user(mem, root, start + i, 2);
        if !pa.0 {
            return 0;
        }
        let byte = name.load(pa.1);
        if byte == 0 {
            return i;
        }
        if i == 27 {
            return 0;
        }
        name.put(i, byte);
        i += 1;
    }
    0
}

/// First component is deny, open, create, or truncate. Other components
/// are read and write permissions, following the chapter's exact flag rules.
//@ #[total]
pub fn intent(flags: u32, exists: bool) -> (u8, bool, bool)
//@ ensures action { result.0 ≡ specs.syscall.intent flags exists }
//@ ensures read { result.1 ≡ eqb (flags % 2) 0 }
//@ ensures write { result.2 ≡ ltb 0 flags }
{
    let action = if flags & 0xffff_f9fc != 0 {
        0
    } else if exists {
        if flags & 0x600 != 0 {
            3
        } else {
            1
        }
    } else if flags & 0x200 != 0 {
        2
    } else {
        0
    };
    (action, flags % 2 == 0, flags != 0)
}
