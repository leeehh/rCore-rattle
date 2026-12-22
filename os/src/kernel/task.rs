//@ #![dialect(Rust)]
/// Leave one unmapped guard between adjacent 8 KiB stacks. The end
/// (exclusive) must not exceed the lower Sv39 canonical half.
//@ #[total]
pub fn stack(base: u64, tid: u64) -> (bool, u64)
//@ ensures fits { (result.0 ≡ true) ↔ (base + tid * 12288 + 8192 ≤ 0x4000000000) }
//@ ensures bottom { result.0 ≡ true → result.1 ≡ base + tid * 12288 }
//@ ensures reject { result.0 ≡ false → result.1 ≡ 0 }
{
    if base > 0x40_0000_0000 || tid > 0x40_0000_0000 {
        return (false, 0);
    }
    let bottom = base + tid * 12288;
    if bottom + 8192 > 0x40_0000_0000 { (false, 0) } else { (true, bottom) }
}

/// Return a separate consume bit. A valid exit status can itself be -1 or -2.
/// Like the reference ABI, a tid must already be within the slot vector.
//@ #[total]
pub fn wait(me: u64, tid: u64, present: bool, exited: bool, code: u32) -> (bool, u32)
//@ ensures take { (result.0 ≡ true) ↔ (me ≢ tid × present ≡ true × exited ≡ true) }
//@ ensures invalid { me ≡ tid → result.1 ≡ 0xffff_ffff }
//@ ensures absent { present ≡ false → result.1 ≡ 0xffff_ffff }
//@ ensures busy { me ≢ tid → present ≡ true → exited ≡ false → result.1 ≡ 0xffff_fffe }
//@ ensures status { result.0 ≡ true → result.1 ≡ code }
{
    if me == tid || !present {
        (false, 0xffff_ffff)
    } else if !exited {
        (false, 0xffff_fffe)
    } else {
        (true, code)
    }
}

//@ #[total]
pub fn trap_va(tid: u64) -> u64
//@ requires range { tid < 67108863 }
//@ ensures address { result + tid * 4096 ≡ 0xffff_ffff_ffff_e000 }
//@ ensures high { 0xffff_ffc0_0000_0000 ≤ result × result + 4096 ≤ 0xffff_ffff_ffff_f000 }
{
    0xffff_ffff_ffff_e000 - tid * 4096
}
