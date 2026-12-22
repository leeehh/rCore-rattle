//@ #![dialect(Rust)]
//! Single-component names and directory slot selection.

/// Bytes of a file name, excluding the terminating NUL.
pub trait Name {
    //@ ghost size: { Self → ℕ };
    //@ ghost bytes: { Self → ℕ → ℕ };
    fn length(&self) -> u64
//@ ensures count { result ≡ size self.now }
    ;
    fn byte(&self, index: u64) -> u8
//@ requires range { index < size self.now }
    //@ ensures value { result ≡ bytes self.now index }
    ;
}

/// DirEntry reserves one of its 28 bytes for the terminator.
//@ #[total]
pub fn valid<N: Name>(name: &N) -> bool
//@ ensures exact { (result ≡ true) ↔ specs.directory.Legal (N-Name.bytes name.now) (N-Name.size name.now) }
{
    let len = name.length();
    if len == 0 || len > 27 {
        return false;
    }
    if name.byte(0) == 46 && (len == 1 || (len == 2 && name.byte(1) == 46)) {
        return false;
    }
    let mut index = 0u64;
    while index < len {
        let ch = name.byte(index);
        if ch == 0 || ch == 47 {
            return false;
        }
        index += 1;
    }
    true
}

/// The caller holds the filesystem lock. Compare against one stable key.
/// ID zero marks a free slot, regardless of any obsolete name bytes.
pub trait Slots {
    //@ ghost size: { Self → ℕ };
    //@ ghost cells: { Self → ℕ → ℕ × Bool };
    fn length(&self) -> u64
//@ ensures count { result ≡ size self.now }
    ;
    fn entry(&self, index: u64) -> (u32, bool)
//@ requires range { index < size self.now }
    //@ ensures cell { result ≡ cells self.now index }
    ;
}

/// Return the first live match or (for insertion) the first vacant slot.
/// Reaching the directory length means a miss or an append.
//@ #[total]
pub fn scan<S: Slots>(table: &S, vacant: bool) -> (u64, u32)
//@ ensures range { result.0 ≤ S-Slots.size table.now }
//@ ensures first { specs.directory.Skipped (S-Slots.cells table.now) vacant result.0 }
//@ ensures found {
//@     result.0 < S-Slots.size table.now →
//@     specs.directory.Wanted (S-Slots.cells table.now result.0) vacant ×
//@     result.1 ≡ (S-Slots.cells table.now result.0).0
//@ }
//@ ensures miss { result.0 ≡ S-Slots.size table.now → result.1 ≡ 0 }
//@ ensures matched { vacant ≡ false → ((result.1 ≡ 0) ↔ (result.0 ≡ S-Slots.size table.now)) }
{
    let len = table.length();
    let mut index = 0u64;
    while index < len {
        let cell = table.entry(index);
        if vacant {
            if cell.0 == 0 {
                return (index, 0);
            }
        } else if cell.0 != 0 && cell.1 {
            return (index, cell.0);
        }
        index += 1;
    }
    (len, 0)
}
