//@ #![dialect(Rust)]
//! Logical bit addresses are relative to the usable region, not to its bitmap.

/// Serialized access to the valid prefix of the on-disk bitmap.
pub trait Bits {
    //@ ghost used: { Self → ℕ → Bool };
    //@ ghost capacity: { Self → ℕ };

    fn test(&self, bit: u64) -> bool
//@ requires range { bit < capacity self.now }
    //@ ensures bit { result ≡ used self.now bit }
    ;

    fn store(&mut self, bit: u64, value: bool)
    //@ requires range { bit < capacity self.old }
    //@ requires change { used self.old bit ≡ value → ⊥ }
    //@ ensures size { capacity self.new ≡ capacity self.old }
    //@ ensures bit { specs.storage.Set (used self.old) (used self.new) bit value }
    ;
}

/// Decompose the bit into a bitmap sector, u64 word and bit position.
//@ #[total]
pub fn split(index: u64) -> (u64, u64, u64)
//@ ensures bounds { result.1 < 64 × result.2 < 64 }
//@ ensures exact { index ≡ result.0 * 4096 + result.1 * 64 + result.2 }
{
    (index / 4096, (index / 64) % 64, index % 64)
}

/// Search in physical order, including partial words at the end of the disk.
//@ #[total]
pub fn first<B: Bits>(bits: &B, limit: u64) -> u64
//@ requires valid { limit ≡ B-Bits.capacity bits.now }
//@ ensures size { result ≤ limit }
//@ ensures first { specs.storage.Occupied (B-Bits.used bits.now) result }
//@ ensures free { result < limit → B-Bits.used bits.now result ≡ false }
{
    let mut index = 0u64;
    while index < limit {
        if !bits.test(index) {
            return index;
        }
        index += 1;
    }
    limit
}

/// The exclusive limit is the exhausted sentinel.
//@ #[total]
pub fn allocate<B: Bits>(bits: &mut B, limit: u64) -> u64
//@ requires valid { limit ≡ B-Bits.capacity bits.old }
//@ ensures size { result ≤ limit × B-Bits.capacity bits.new ≡ limit }
//@ ensures first { specs.storage.Occupied (B-Bits.used bits.old) result }
//@ ensures full { result ≡ limit → bits.new ≡ bits.old }
//@ ensures claim {
//@   result < limit → B-Bits.used bits.old result ≡ false ×
//@     specs.storage.Set (B-Bits.used bits.old) (B-Bits.used bits.new) result true
//@ }
{
    let bit = first(bits, limit);
    if bit < limit {
        bits.store(bit, true);
    }
    bit
}

//@ #[total]
pub fn release<B: Bits>(bits: &mut B, limit: u64, bit: u64) -> bool
//@ requires valid { limit ≡ B-Bits.capacity bits.old }
//@ ensures allowed { (result ≡ true) ↔ (bit < limit × B-Bits.used bits.old bit ≡ true) }
//@ ensures size { B-Bits.capacity bits.new ≡ limit }
//@ ensures unchanged { result ≡ false → bits.new ≡ bits.old }
//@ ensures released { result ≡ true → specs.storage.Set (B-Bits.used bits.old) (B-Bits.used bits.new) bit false }
{
    if bit >= limit || !bits.test(bit) {
        return false;
    }
    bits.store(bit, false);
    true
}
