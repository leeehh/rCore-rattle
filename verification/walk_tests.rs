use crate::hal::walk::PhysMem;
use crate::kernel::mm::{pte, walk};
use std::collections::BTreeMap;

// Indexing a slot not declared in this fixture panics. In particular the
// walker must never touch a child after a failed parent validity check.
#[derive(Default)]
struct Tables(BTreeMap<(u64, u64), u64>);

impl PhysMem for Tables {
    fn read_pte(&self, page: u64, index: u64) -> u64 {
        self.0[&(page, index)]
    }
}

#[test]
fn upper_half_walk_stops_at_each_missing_link() {
    let va = walk::extend((511 << 30) | (37 << 21) | (169 << 12) | 0xfed);
    assert_eq!(va >> 39, (1 << 25) - 1);
    let mut tables = Tables::default();
    tables.0.insert((5, 511), 0);
    assert_eq!(walk::lookup(&tables, 5, va), (false, 0));

    tables.0.insert((5, 511), pte::encode(7, 1));
    tables.0.insert((7, 37), pte::encode(9, 0));
    assert_eq!(walk::lookup(&tables, 5, va), (false, 0));

    tables.0.insert((7, 37), pte::encode(9, 1));
    assert_eq!(walk::slot(&tables, 5, va), (true, 9, 169));
    tables.0.insert((9, 169), pte::encode(11, 23));
    assert_eq!(walk::translate_va(&tables, 5, va), (true, 0xbfed));
    assert!(pte::revoke(tables.0.get_mut(&(9, 169)).unwrap()));
    assert_eq!(walk::lookup(&tables, 5, va), (true, 0));
}

#[test]
fn publish_preserves_all_flag_bits_and_refuses_overwrite() {
    for page in [0, 1, (1 << 44) - 1] {
        assert_eq!(pte::root(pte::token(page) | (0xabcd << 44)), page);
        for flags in 0..=u8::MAX {
            let mut word = 0;
            assert!(pte::publish(&mut word, page, flags));
            assert!(!pte::publish(&mut word, 1, 2));
            assert_eq!(word, (page << 10) | u64::from(flags | 1));
            assert_eq!(pte::ppn(word), page);
            assert_eq!(pte::flags(word), flags | 1);
            assert!(pte::revoke(&mut word));
            assert!(!pte::revoke(&mut word));
            assert_eq!(word, 0);
        }
    }
}
