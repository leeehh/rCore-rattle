//@ #![dialect(Rust)]
use crate::hal::gpu::Display;

pub const USER_BASE: u64 = 0x1000_0000;
pub const USER_RW: u8 = 0x16;

//@ #[total]
pub fn valid(base: u64, len: u64) -> bool
//@ ensures usable { (result ≡ true) ↔ specs.gpu.Valid base len }
{
    base >= 0x8020_0000 && base < 0x8800_0000 && base % 4096 == 0
        && len > 0 && len <= 0x8800_0000 - base && len % 4096 == 0
}

/// Zero denotes an invalid device allocation. The caller retains the panic path.
//@ #[total]
pub fn framebuffer<D: Display>(port: &mut D) -> u64
//@ requires fresh { D-Display.mapped port.old ≡ false }
//@ ensures accepted { (result ≡ 0x10000000) ↔ specs.gpu.Valid (D-Display.base port.old) (D-Display.bytes port.old) }
//@ ensures rejected { result ≢ 0x10000000 → result ≡ 0 × port.new ≡ port.old }
//@ ensures installed {
//@     result ≢ 0 → D-Display.mapped port.new ≡ true × D-Display.flags port.new ≡ 22
//@     × D-Display.user port.new ≡ result × D-Display.stop port.new ≡ result + D-Display.bytes port.old
//@     × result + D-Display.offset port.new * 4096 ≡ D-Display.base port.old
//@ }
{
    let fb = port.framebuffer();
    if !valid(fb.0, fb.1) {
        return 0;
    }
    let delta = (fb.0 - USER_BASE) / 4096;
    port.map(USER_BASE, USER_BASE + fb.1, delta, USER_RW);
    USER_BASE
}

//@ #[total]
pub fn flush<D: Display>(port: &mut D) -> u64
//@ ensures done { result ≡ 0 × D-Display.dirty port.new ≡ false }
//@ ensures stable { D-Display.mapped port.new ≡ D-Display.mapped port.old × D-Display.base port.new ≡ D-Display.base port.old × D-Display.bytes port.new ≡ D-Display.bytes port.old }
{
    port.flush();
    0
}

/// A fork copies private frames. Shared linear mappings already name the
/// same page. Constructing two mutable slices of that page would alias.
//@ #[total]
pub fn copy_page(source: u64, dest: u64) -> bool
//@ ensures private { (result ≡ true) ↔ (source ≢ dest) }
{
    source != dest
}
