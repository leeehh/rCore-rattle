//@ #![dialect(Rust)]
//! Serial directory commits. The filesystem lock covers lookup, validation,
//! mutation, and writeback. Slots are entry indices, not byte offsets.

/// A handle is stamped at lookup. Only final unlink advances the stamp.
//@ #[total]
pub fn live(opened: u64, current: u64) -> bool
//@ ensures identity { (result ≡ true) ↔ (opened ≡ current) }
{
    opened == current
}

/// Maximum size with 27 direct, 128 singly indirect and 128² doubly
/// indirect 512-byte blocks. Zero-length writes never extend the file.
//@ #[total]
pub fn end(offset: u64, length: u64) -> (bool, u64)
//@ ensures fits { (result.0 ≡ true) ↔ (0 < length × offset + length ≤ 8467968) }
//@ ensures limit { result.0 ≡ true → result.1 ≡ offset + length }
//@ ensures failure { result.0 ≡ false → result.1 ≡ 0 }
{
    if length == 0 || length > 8_467_968 || offset > 8_467_968 - length {
        (false, 0)
    } else {
        (true, offset + length)
    }
}

/// A vacant directory entry and the target of the insertion. For create,
/// prepare a private inode first. Linking uses the existing inode directly.
pub trait Addition {
    //@ ghost phase: { Self → ℕ };
    //@ ghost key: { Self → ℕ };
    //@ ghost slot: { Self → ℕ };
    //@ ghost links: { Self → ℕ };

    fn initialize(&mut self) -> u32
//@ requires empty { phase self.old ≡ 0 × key self.old ≡ 0 × links self.old ≡ 0 }
    //@ ensures file { phase self.new ≡ 1 × key self.new ≡ result × 0 < result × links self.new ≡ 1 }
    ;

    fn insert(&mut self, index: u64, id: u32)
    //@ requires file { phase self.old ≤ 1 × key self.old ≡ id × 0 < id × 0 < links self.old }
    //@ ensures name { phase self.new ≡ 2 × slot self.new ≡ index × key self.new ≡ id }
    //@ ensures unchanged { links self.new ≡ links self.old }
    ;

    fn increment(&mut self, id: u32, count: u32)
    //@ requires added { phase self.old ≡ 2 × key self.old ≡ id × links self.old + 1 ≡ count }
    //@ ensures counted { phase self.new ≡ 2 × key self.new ≡ id × slot self.new ≡ slot self.old × links self.new ≡ count }
    ;

    fn sync(&mut self)
    //@ requires published { phase self.old ≡ 2 }
    //@ ensures done { phase self.new ≡ 3 × key self.new ≡ key self.old × slot self.new ≡ slot self.old × links self.new ≡ links self.old }
    ;
}

/// The root ID is also the failure sentinel. A zero existing count means
/// that the source was absent or not a regular file.
//@ #[total]
pub fn add<P: Addition>(
    port: &mut P,
    create: bool,
    exists: bool,
    slot: u64,
    id: u32,
    links: u32,
) -> u32
//@ requires start { P-Addition.phase port.old ≡ 0 × P-Addition.key port.old ≡ id × P-Addition.links port.old ≡ links }
//@ requires empty { create ≡ true → id ≡ 0 × links ≡ 0 }
//@ ensures fresh { create ≡ true → ((0 < result) ↔ (exists ≡ false)) }
//@ ensures alias { create ≡ false → ((0 < result) ↔ (exists ≡ false × 0 < id × 0 < links × links < 0xffff_ffff)) }
//@ ensures same { create ≡ false → 0 < result → result ≡ id }
//@ ensures refused { result ≡ 0 → port.new ≡ port.old }
//@ ensures name { 0 < result → P-Addition.phase port.new ≡ 3 × P-Addition.key port.new ≡ result × P-Addition.slot port.new ≡ slot }
//@ ensures count { 0 < result → P-Addition.links port.new ≡ links + 1 }
{
    if exists {
        return 0;
    }
    if create {
        let fresh = port.initialize();
        port.insert(slot, fresh);
        port.sync();
        fresh
    } else {
        if id == 0 || links == 0 || links == 0xffff_ffff {
            return 0;
        }
        port.insert(slot, id);
        port.increment(id, links + 1);
        port.sync();
        id
    }
}

/// The removal protocol releases the data before the inode bit, and
/// invalidates all existing handles before either resource can be reused.
pub trait Removal {
    //@ ghost phase: { Self → ℕ };
    //@ ghost key: { Self → ℕ };
    //@ ghost slot: { Self → ℕ };
    //@ ghost links: { Self → ℕ };
    //@ ghost stamp: { Self → ℕ };

    fn erase(&mut self, index: u64)
    //@ requires present { phase self.old ≡ 0 × slot self.old ≡ index × 0 < key self.old × 0 < links self.old }
    //@ ensures absent { phase self.new ≡ 1 × key self.new ≡ key self.old × stamp self.new ≡ stamp self.old × links self.new ≡ links self.old }
    ;

    fn decrement(&mut self, id: u32, count: u32)
    //@ requires removed { phase self.old ≡ 1 × key self.old ≡ id × links self.old ≡ count + 1 }
    //@ ensures counted { phase self.new ≡ 2 × key self.new ≡ id × stamp self.new ≡ stamp self.old × links self.new ≡ count }
    ;

    fn retire(&mut self, id: u32, next: u64)
    //@ requires last { phase self.old ≡ 2 × key self.old ≡ id × links self.old ≡ 0 × next ≡ stamp self.old + 1 }
    //@ ensures dead { phase self.new ≡ 3 × key self.new ≡ id × stamp self.new ≡ next × links self.new ≡ 0 }
    ;

    fn clear(&mut self, id: u32)
    //@ requires dead { phase self.old ≡ 3 × key self.old ≡ id × links self.old ≡ 0 }
    //@ ensures empty { phase self.new ≡ 4 × key self.new ≡ id × stamp self.new ≡ stamp self.old × links self.new ≡ 0 }
    ;

    fn free(&mut self, id: u32)
    //@ requires empty { phase self.old ≡ 4 × key self.old ≡ id × links self.old ≡ 0 }
    //@ ensures reclaimed { phase self.new ≡ 5 × key self.new ≡ id × stamp self.new ≡ stamp self.old × links self.new ≡ 0 }
    ;

    fn sync(&mut self)
    //@ requires committed { (phase self.old ≡ 2 × 0 < links self.old) ⊎ (phase self.old ≡ 5 × links self.old ≡ 0) }
    //@ ensures done { phase self.new ≡ phase self.old + 1 × key self.new ≡ key self.old × stamp self.new ≡ stamp self.old × links self.new ≡ links self.old }
    ;
}

/// Reject stamp overflow before modifying the directory, even on the
/// final link. A nonfinal removal never changes the handle generation.
//@ #[total]
pub fn remove<P: Removal>(port: &mut P, slot: u64, id: u32, links: u32, generation: u64) -> bool
//@ requires start { P-Removal.phase port.old ≡ 0 × P-Removal.key port.old ≡ id × P-Removal.links port.old ≡ links }
//@ requires matched { P-Removal.slot port.old ≡ slot × P-Removal.stamp port.old ≡ generation }
//@ ensures success { (result ≡ true) ↔ (0 < id × 0 < links × (links ≡ 1 → generation < 0xffff_ffff_ffff_ffff)) }
//@ ensures refused { result ≡ false → port.new ≡ port.old }
//@ ensures count { result ≡ true → P-Removal.key port.new ≡ id × P-Removal.links port.new + 1 ≡ links }
//@ ensures keep { result ≡ true → 1 < links → P-Removal.phase port.new ≡ 3 × P-Removal.stamp port.new ≡ generation }
//@ ensures reclaim { result ≡ true → links ≡ 1 → P-Removal.phase port.new ≡ 6 × P-Removal.stamp port.new ≡ generation + 1 }
{
    if id == 0 || links == 0 || (links == 1 && generation == 0xffff_ffff_ffff_ffff) {
        return false;
    }
    port.erase(slot);
    port.decrement(id, links - 1);
    if links == 1 {
        port.retire(id, generation + 1);
        port.clear(id);
        port.free(id);
    }
    port.sync();
    true
}
