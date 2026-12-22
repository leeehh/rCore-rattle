//@ #![dialect(Rust)]
//! A slot traversal is shared between installing a growth suffix and
//! collecting every block for truncation. A slot must match its exact rank.

use crate::verified::layout;

/// During growth the source is the list of reserved IDs, the target is
/// the tree. During reclamation the source is the tree, the target is the
/// list of IDs to release. The source stays valid until traversal finishes.
pub trait Tree {
    //@ ghost cursor: { Self → ℕ };
    //@ ghost watch: { Self → ℕ };
    //@ ghost source: { Self → ℕ };
    //@ ghost target: { Self → ℕ };
    //@ ghost visits: { Self → ℕ };

    fn visit(&mut self, slot: (u8, u64, u64))
    //@ requires valid { specs.storage.Legal slot }
    //@ requires sequential { specs.storage.rank slot ≡ cursor self.old }
    //@ ensures advance { cursor self.new ≡ cursor self.old + 1 }
    //@ ensures stable { watch self.new ≡ watch self.old × source self.new ≡ source self.old }
    //@ ensures copied { target self.new ≡ cond (eqb (watch self.old) (cursor self.old)) (source self.old) (target self.old) }
    //@ ensures count { visits self.new ≡ visits self.old + cond (eqb (watch self.old) (cursor self.old)) 1 0 }
    ;
}

//@ #[total]
pub fn visit<T: Tree>(tree: &mut T, old: u64, end: u64)
//@ requires file { old ≤ end × end ≤ 16540 }
//@ requires start { T-Tree.cursor tree.old ≡ specs.storage.physical old × T-Tree.visits tree.old ≡ 0 }
//@ ensures finished { T-Tree.cursor tree.new ≡ specs.storage.physical end }
//@ ensures stable { T-Tree.watch tree.new ≡ T-Tree.watch tree.old × T-Tree.source tree.new ≡ T-Tree.source tree.old }
//@ ensures once {
//@    T-Tree.visits tree.new ≡ specs.storage.changed (specs.storage.physical old) (specs.storage.physical end)
//@        (T-Tree.watch tree.old) 0 1
//@ }
//@ ensures copy {
//@    T-Tree.target tree.new ≡ specs.storage.changed (specs.storage.physical old) (specs.storage.physical end)
//@        (T-Tree.watch tree.old) (T-Tree.target tree.old) (T-Tree.source tree.old)
//@ }
{
    let start = layout::physical(old);
    let stop = layout::physical(end);
    let mut rank = start;
    while rank < stop {
        tree.visit(layout::slot(rank));
        rank += 1;
    }
}

/// One arbitrary byte in the transfer window is observed. For a read it
/// moves from the file to the destination, for a write in reverse.
pub trait Transfer {
    //@ ghost base: { Self → ℕ };
    //@ ghost cursor: { Self → ℕ };
    //@ ghost watch: { Self → ℕ };
    //@ ghost source: { Self → ℕ };
    //@ ghost target: { Self → ℕ };

    fn fragment(&mut self, block: u64, offset: u64, position: u64, count: u64)
    //@ requires valid { block < 16540 × 0 < count × offset + count ≤ 512 }
    //@ requires sequential { block * 512 + offset ≡ base self.old + position × position ≡ cursor self.old }
    //@ ensures advance { cursor self.new ≡ position + count × base self.new ≡ base self.old }
    //@ ensures stable { watch self.new ≡ watch self.old × source self.new ≡ source self.old }
    //@ ensures copied { target self.new ≡ specs.storage.changed position (position + count) (watch self.old) (target self.old) (source self.old) }
    ;
}

/// Copy an exact prefix of the request, clipped by EOF even when the
/// original offset is beyond the new size after another open truncated it.
//@ #[total]
pub fn transfer<P: Transfer>(port: &mut P, size: u64, start: u64, request: u64) -> u64
//@ requires file { size ≤ 8468480 }
//@ requires ready { P-Transfer.base port.old ≡ start × P-Transfer.cursor port.old ≡ 0 }
//@ ensures clipped { result ≡ specs.storage.bounded size start request × result ≤ request }
//@ ensures progress { P-Transfer.cursor port.new ≡ result }
//@ ensures stable { P-Transfer.watch port.new ≡ P-Transfer.watch port.old × P-Transfer.source port.new ≡ P-Transfer.source port.old }
//@ ensures effect { P-Transfer.target port.new ≡ specs.storage.effect (P-Transfer.watch port.old) result (P-Transfer.target port.old) (P-Transfer.source port.old) }
//@ ensures empty { result ≡ 0 → port.new ≡ port.old }
{
    if start >= size || request == 0 {
        return 0;
    }
    let available = size - start;
    let len = if request < available {
        request
    } else {
        available
    };
    let mut done = 0u64;
    while done < len {
        let addr = start + done;
        let offset = addr % 512;
        let room = 512 - offset;
        let left = len - done;
        let take = if left < room { left } else { room };
        port.fragment(addr / 512, offset, done, take);
        done += take;
    }
    done
}
