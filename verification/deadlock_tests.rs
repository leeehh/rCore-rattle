//! Compare the shared scan with an independent enumeration of safe orders.
use crate::hal::deadlock::Scratch;
use crate::kernel::deadlock::{admit, configure, denial, enable, grant, is_safe, release};

#[derive(Clone, Default)]
struct Board {
    needs: Vec<Option<usize>>,
    held: Vec<[u64; 2]>,
    work: [u64; 2],
    order: Vec<usize>,
}

impl Scratch for Board {
    fn rows(&self) -> u64 {
        self.needs.len() as u64
    }

    fn inspect(&self, i: u64) -> (bool, bool, bool) {
        let i = i as usize;
        let pending = self.needs[i];
        (
            self.order.contains(&i),
            pending.is_some(),
            pending.is_some_and(|r| self.work[r] != 0),
        )
    }

    fn finish(&mut self, i: u64) {
        let i = i as usize;
        assert!(!self.order.contains(&i));
        assert!(self.needs[i].is_none_or(|r| self.work[r] != 0));
        self.order.push(i);
        self.work[0] += self.held[i][0];
        self.work[1] += self.held[i][1];
    }
}

#[test]
fn all_orders() {
    assert!(is_safe(&mut Board::default()));
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    for requests in 0..27 {
        let needs: Vec<_> = [1, 3, 9]
            .iter()
            .map(|scale| [None, Some(0), Some(1)][(requests / scale) % 3])
            .collect();
        for flags in 0..64 {
            let held: Vec<_> = (0..3)
                .map(|i| [(flags >> (2 * i)) & 1, (flags >> (2 * i + 1)) & 1])
                .collect();
            for stock in 0..9 {
                let work = [stock % 3, stock / 3];
                let possible = orders.iter().any(|order| {
                    order.iter().enumerate().all(|(k, &i)| {
                        needs[i].is_none_or(|r| {
                            work[r] > 0 || order[..k].iter().any(|&j| held[j][r] > 0)
                        })
                    })
                });
                let mut board = Board {
                    needs: needs.clone(),
                    held: held.clone(),
                    work,
                    order: vec![],
                };
                assert_eq!(is_safe(&mut board), possible);
                assert_eq!(board.order.len() == 3, possible);
                assert_eq!(board.needs, needs);
                assert_eq!(board.held, held);
            }
        }
    }
}

#[test]
fn trial_and_retry() {
    let cycle = Board {
        needs: vec![Some(0), Some(1)],
        held: vec![[0, 1], [1, 0]],
        ..Board::default()
    };
    let mut trial = cycle.clone();
    assert_eq!(admit(&mut trial, true, 1, 1), (false, 0));
    assert_eq!(denial() as i64, -0xdead);
    assert!(trial.order.is_empty());
    assert_eq!(trial.work, [0, 0]);
    assert_eq!(admit(&mut trial, false, 1, 1), (true, 1));
    assert!(trial.order.is_empty());
    trial.work[1] = 1;
    assert_eq!(admit(&mut trial, true, 1, 1), (true, 1));
    assert_eq!(trial.order, [1, 0]);
    assert_eq!(trial.work, [1, 2]);
    assert_eq!(cycle.work, [0, 0]);
}

#[test]
fn detection_flags() {
    for command in [0, 1, 2, u64::MAX] {
        for bits in 0..16 {
            let old = (bits & 1 != 0, bits & 2 != 0);
            let (mut m, mut s) = old;
            let rc = configure(command, bits & 4 != 0, bits & 8 != 0, &mut m, &mut s);
            match command {
                0 => assert_eq!((rc, m, s), (0, false, false)),
                1 if bits & 12 == 12 => assert_eq!((rc, m, s), (0, true, true)),
                _ => assert_eq!((rc as i64, (m, s)), (-1, old)),
            }
        }
    }
}

#[test]
fn handoff_and_notify() {
    let (available, held) = release(0, 1);
    assert_eq!((available, held), (1, 0));
    assert_eq!(grant(available, 0), (0, 1));
    assert_eq!(release(0, 0), (1, 0));
    assert_eq!(release(5, 7), (6, 6));
    assert_eq!(grant(3, 2), (2, 3));
}

#[test]
fn validate_both_classes() {
    let unsafe_board = Board {
        needs: vec![Some(0)],
        held: vec![[1, 0]],
        ..Board::default()
    };
    let mut enabled = (false, false);
    for unsafe_mask in 0..4 {
        let make = |bit| {
            if unsafe_mask & bit == 0 {
                Board::default()
            } else {
                unsafe_board.clone()
            }
        };
        let rc = enable(
            1,
            &mut make(1),
            &mut make(2),
            &mut enabled.0,
            &mut enabled.1,
        );
        assert_eq!(rc as i64, if unsafe_mask == 0 { 0 } else { -1 });
        assert_eq!(enabled, (true, true));
    }
    let rc = enable(
        0,
        &mut unsafe_board.clone(),
        &mut unsafe_board.clone(),
        &mut enabled.0,
        &mut enabled.1,
    );
    assert_eq!((rc, enabled), (0, (false, false)));
}
