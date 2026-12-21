//! Storage witnesses for the shared allocator, map and revoke loops.
use crate::hal::frames::{Fresh, LeafView, Pages};
use crate::kernel::mm::frames;

impl Fresh for [u8; 4096] {
    fn clear_byte(&mut self, offset: u64) {
        self[offset as usize] = 0;
    }
}

#[test]
fn frame_supply() {
    let mut bytes = [0xa5u8; 4096];
    frames::clear(&mut bytes);
    assert_eq!(bytes, [0; 4096]);
    for cursor in 8..=16 {
        assert_eq!(
            frames::select(8, cursor, 16, 16),
            (cursor, (cursor + 1).min(16))
        );
        for head in 8..cursor {
            assert_eq!(frames::select(8, cursor, 16, head), (head, cursor));
        }
        for frame in 0..=17 {
            assert_eq!(
                frames::releasable(8, cursor, frame, false),
                (8..cursor).contains(&frame)
            );
            assert!(!frames::releasable(8, cursor, frame, true));
        }
    }
}

#[test]
fn canonical_requests() {
    let high = 0xffff_ffc0_0000_0000;
    let trap = 0xffff_ffff_ffff_e000;
    for prot in 1..=7 {
        let flags = (16 + 2 * prot) as u8;
        assert_eq!(frames::request(0, 0, prot), (1, 0, 0));
        for start in [0, 4096, high, trap - 8192] {
            for len in [1, 4096, 4097, 8192] {
                assert_eq!(
                    frames::request(start, len, prot),
                    (2, start + ((len + 4095) & !4095), flags)
                );
            }
        }
    }
    for (start, len, prot) in [
        (1, 0, 1),
        (0, 0, 0),
        (0, 0, 8),
        (0, u64::MAX, 7),
        (0, high, 7),
        (0x40_0000_0000, 1, 1),
        (high - 4096, 4096, 3),
        (trap, 1, 1),
        (trap - 4096, 4097, 7),
        (trap, 8192, 1),
    ] {
        assert_eq!(frames::request(start, len, prot).0, 0);
    }
}

#[test]
fn heap_and_whole_area() {
    let limit = 0x40_0000_0000;
    assert_eq!(frames::adjust(8, 10, true, 2), (true, 8));
    assert_eq!(frames::adjust(8, 10, true, 3), (false, 10));
    assert_eq!(frames::adjust(8, 10, true, 1 << 31), (false, 10));
    assert_eq!(frames::adjust(8, 4095, false, 1), (true, 4096));
    assert_eq!(frames::adjust(8, limit - 1, false, 1), (false, limit - 1));
    assert_eq!(frames::commit(4096, 4097, true), (4097, 4096));
    assert_eq!(frames::commit(4096, 4097, false), (4096, u64::MAX));
    assert!(frames::removable(true, 8, 12, 8, 12));
    assert!(!frames::removable(false, 8, 12, 8, 12));
    assert!(!frames::removable(true, 8, 12, 9, 12));
    assert!(!frames::removable(true, 8, 12, 8, 13));
}

#[derive(Default)]
struct Table {
    leaves: [u8; 8],
    held: [bool; 8],
    no_data: Option<u64>,
    no_table: Option<u64>,
}

impl LeafView for Table {
    fn valid(&self, vpn: u64) -> bool {
        self.leaves[vpn as usize] & 1 != 0
    }
}

impl Pages for Table {
    fn reserve(&mut self, vpn: u64) -> bool {
        assert!(!self.held[vpn as usize]);
        let ok = self.no_data != Some(vpn);
        self.held[vpn as usize] = ok;
        ok
    }
    fn install(&mut self, vpn: u64, flags: u8) -> bool {
        assert!(self.held[vpn as usize] && !self.valid(vpn));
        if self.no_table == Some(vpn) {
            return false;
        }
        self.leaves[vpn as usize] = flags;
        true
    }
    fn clear_leaf(&mut self, vpn: u64) {
        assert!(self.held[vpn as usize] && self.valid(vpn));
        self.leaves[vpn as usize] = 0;
    }
    fn release(&mut self, vpn: u64) {
        assert!(self.held[vpn as usize] && !self.valid(vpn));
        self.held[vpn as usize] = false;
    }
}

#[test]
fn interrupted_install() {
    for failure in 1..=7 {
        for staged in [false, true] {
            let mut pages = Table {
                no_data: (!staged).then_some(failure),
                no_table: staged.then_some(failure),
                ..Table::default()
            };
            pages.leaves[0] = 11;
            pages.leaves[7] = 7;
            assert_eq!(frames::inspect(&pages, 1, 8, false), 7);
            assert_eq!(frames::publish(&mut pages, 1, 8, 22, false), (0, 7, 1));
            assert!(!pages.held.contains(&true));
            let status = if failure == 7 { 2 } else { 1 };
            assert_eq!(
                frames::publish(&mut pages, 1, 7, 22, false),
                (status, failure, 7)
            );
            assert_eq!(frames::inspect(&pages, 1, 7, true), failure);
            for i in 1..7 {
                assert_eq!(pages.leaves[i], if (i as u64) < failure { 23 } else { 0 });
                assert_eq!(pages.held[i], (i as u64) < failure + u64::from(staged));
            }
            if failure == 7 {
                assert!(frames::withdraw(&mut pages, 1, 7));
                assert!(!pages.held.contains(&true));
                assert_eq!(pages.leaves, [11, 0, 0, 0, 0, 0, 0, 7]);
            }
            assert_eq!((pages.leaves[0], pages.leaves[7]), (11, 7));
        }
    }
}

#[test]
fn heap_failure_and_retry() {
    let mut pages = Table {
        no_table: Some(4),
        ..Table::default()
    };
    assert_eq!(frames::publish(&mut pages, 2, 6, 22, true), (1, 4, 2));
    let (leaves, held) = (pages.leaves, pages.held);
    assert!(!frames::withdraw(&mut pages, 2, 6));
    assert_eq!(frames::publish(&mut pages, 2, 6, 22, true), (0, 2, 2));
    assert_eq!((pages.leaves, pages.held), (leaves, held));
}
