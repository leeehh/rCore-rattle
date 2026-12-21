//@ #![dialect(Rust)]
//! Install all resident applications before the first user instruction.

/// First application slot.
pub const APP_BASE: u64 = 0x8040_0000;
/// Capacity of each application slot in bytes.
pub const APP_SIZE_LIMIT: u64 = 0x2_0000;

/// Clear the entire window and copy the image prefix. The base address
/// relates the window to the pointwise memory contract on the verification path.
//@ #[total]
pub fn load<P: crate::hal::loader::Window>(port: &mut P, base: u64, len: u64)
//@ requires fits { len ≤ 0x20000 }
//@ requires addr { P-Window.base port.old ≡ base × base ≤ 0x805e0000 }
//@ requires image { P-Window.size port.old ≡ len }
//@ requires fresh { P-Window.cleared port.old ≡ 0 × P-Window.copied port.old ≡ 0 }
//@ ensures observer { P-Window.watch port.new ≡ P-Window.watch port.old }
//@ ensures image { P-Window.source port.new ≡ P-Window.source port.old × P-Window.size port.new ≡ len }
//@ ensures memory {
//@     P-Window.byte port.new ≡ specs.loaded base len (P-Window.watch port.old)
//@         (P-Window.source port.old) (P-Window.byte port.old)
//@ }
//@ ensures complete { P-Window.cleared port.new ≡ 0x20000 × P-Window.copied port.new ≡ len }
//@ ensures location { P-Window.base port.new ≡ base }
{
    let _ = base;
    let mut zero: u64 = 0;
    while zero < APP_SIZE_LIMIT {
        port.clear_byte(zero);
        zero += 1;
    }
    let mut offset: u64 = 0;
    while offset < len {
        let byte = port.read_byte(offset);
        port.write_byte(offset, byte);
        offset += 1;
    }
}

/// Slot starts are ordered and the last byte is below 0x80600000.
//@ #[total]
pub fn entry(id: u64) -> u64
//@ requires valid { id < 16 }
//@ ensures place { result ≡ specs.slot id }
//@ ensures bound { result + 0x20000 ≤ 0x80600000 }
//@ ensures disjoint { (j : ℕ) → j < id → specs.slot j + 0x20000 ≤ result }
{
    APP_BASE + (id << 17)
}

/// Install precisely the valid prefix. Synchronize instruction fetch once.
//@ #[total]
pub fn load_all<P: crate::hal::loader::Images>(port: &mut P, total: u64)
//@ requires number { 1 ≤ total × total ≤ 16 × P-Images.total port.old ≡ total }
//@ requires open { P-Images.count port.old ≡ 0 × P-Images.synced port.old ≡ false }
//@ ensures synced { P-Images.count port.new ≡ total × P-Images.synced port.new ≡ true }
//@ ensures memory {
//@     P-Images.byte port.new ≡ specs.installed 0x80400000 (specs.slot total)
//@     (P-Images.watch port.old) (P-Images.target port.old) (P-Images.byte port.old)
//@ }
//@ ensures view { P-Images.watch port.new ≡ P-Images.watch port.old × P-Images.target port.new ≡ P-Images.target port.old }
{
    let mut index: u64 = 0;
    while index < total {
        port.install(index, entry(index));
        index += 1;
    }
    port.fence_i();
}
