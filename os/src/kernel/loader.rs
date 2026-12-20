//@ #![dialect(Rust)]
//! Install one application before returning to user mode.

/// Fixed user entry address.
pub const APP_BASE: u64 = 0x8040_0000;
/// Capacity of the shared application window in bytes.
pub const APP_SIZE_LIMIT: u64 = 0x2_0000;

/// Clear the entire window, copy the image prefix, then synchronize fetches.
//@ #[total]
pub fn load<P: crate::hal::loader::Window>(port: &mut P, len: u64)
//@ requires fits { len ≤ 0x20000 }
//@ requires image { P-Window.size port.old ≡ len }
//@ requires fresh { P-Window.cleared port.old ≡ 0 × P-Window.copied port.old ≡ 0 × P-Window.fenced port.old ≡ false }
//@ ensures observer { P-Window.watch port.new ≡ P-Window.watch port.old }
//@ ensures image { P-Window.source port.new ≡ P-Window.source port.old × P-Window.size port.new ≡ len }
//@ ensures memory {
//@     P-Window.byte port.new ≡ specs.loaded len (P-Window.watch port.old)
//@         (P-Window.source port.old) (P-Window.byte port.old)
//@ }
//@ ensures complete { P-Window.cleared port.new ≡ 0x20000 × P-Window.copied port.new ≡ len }
//@ ensures synced { P-Window.fenced port.new ≡ true }
{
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
    port.fence_i();
}
