//@ #![dialect(Rust)]
//! Hit first, append if possible, otherwise replace the first unpinned entry.
pub trait Slots {
    //@ ghost blocks: { Self → ℕ → ℕ };
    //@ ghost pinned: { Self → ℕ → Bool };
    //@ ghost count: { Self → ℕ };

    fn entry(&self, index: u64) -> (u64, bool)
//@ requires inside { index < count self.now }
    //@ ensures info { result.0 ≡ blocks self.now index × result.1 ≡ pinned self.now index }
    ;
}

/// 0 hit, 1 append, 2 evict, 3 no free cache entry.
//@ #[total]
pub fn select<Q: Slots>(queue: &Q, count: u64, block: u64) -> (u8, u64)
//@ requires size { count ≡ Q-Slots.count queue.now × count ≤ 16 }
//@ ensures cases { result.0 ≤ 3 × result.1 ≤ count }
//@ ensures hit { result.0 ≡ 0 → result.1 < count × Q-Slots.blocks queue.now result.1 ≡ block × specs.storage.Miss (Q-Slots.blocks queue.now) block result.1 }
//@ ensures miss { 0 < result.0 → specs.storage.Miss (Q-Slots.blocks queue.now) block count }
//@ ensures append { result.0 ≡ 1 → count < 16 × result.1 ≡ count }
//@ ensures victim { result.0 ≡ 2 → count ≡ 16 × result.1 < count × Q-Slots.pinned queue.now result.1 ≡ false × specs.storage.Pinned (Q-Slots.pinned queue.now) result.1 }
//@ ensures exhausted { result.0 ≡ 3 → count ≡ 16 × specs.storage.Pinned (Q-Slots.pinned queue.now) count }
{
    let mut index = 0u64;
    let mut victim = count;
    while index < count {
        let slot = queue.entry(index);
        if slot.0 == block {
            return (0, index);
        }
        if !slot.1 && victim == count {
            victim = index;
        }
        index += 1;
    }
    if count < 16 {
        (1, count)
    } else if victim < count {
        (2, victim)
    } else {
        (3, count)
    }
}

/// An arbitrary byte of one cached sector and its backing disk.
pub trait Line {
    //@ ghost dirty: { Self → Bool };
    //@ ghost latest: { Self → ℕ };
    //@ ghost disk: { Self → ℕ };

    fn modified(&self) -> bool
//@ ensures state { result ≡ dirty self.now }
    ;

    fn write_back(&mut self)
    //@ requires needed { dirty self.old ≡ true }
    //@ ensures flushed { disk self.new ≡ latest self.old × latest self.new ≡ latest self.old × dirty self.new ≡ true }
    ;

    fn clean(&mut self)
    //@ requires written { disk self.old ≡ latest self.old }
    //@ ensures cleaned { dirty self.new ≡ false × latest self.new ≡ latest self.old × disk self.new ≡ disk self.old }
    ;
}

//@ #[total]
pub fn sync<L: Line>(line: &mut L)
//@ requires coherent { L-Line.dirty line.old ≡ false → L-Line.disk line.old ≡ L-Line.latest line.old }
//@ ensures ready { L-Line.dirty line.new ≡ false × L-Line.disk line.new ≡ L-Line.latest line.old × L-Line.latest line.new ≡ L-Line.latest line.old }
//@ ensures unchanged { L-Line.dirty line.old ≡ false → line.new ≡ line.old }
{
    if line.modified() {
        line.write_back();
        line.clean();
    }
}
