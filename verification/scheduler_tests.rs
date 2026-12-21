//! Exhaust the live subsets of the admitted slots, including all self-switches.
use crate::kernel::task::{Scheduler, DONE};

#[test]
fn every_live_set() {
    let mut cases = 0;
    for total in 1..=16u64 {
        let initial = Scheduler::new(total);
        assert_eq!(
            (initial.current, initial.retired, initial.total),
            (0, 0, total)
        );
        for current in 0..total {
            for retired in 0..(1u64 << total) {
                if retired & (1 << current) != 0 {
                    continue;
                }
                for retire in [false, true] {
                    let mut tasks = Scheduler {
                        total,
                        current,
                        retired,
                    };
                    let expected_mask = if retire {
                        retired | (1 << current)
                    } else {
                        retired
                    };
                    // The reference kernel scans a range and takes the remainder.
                    let expected = (current + 1..=current + total)
                        .map(|slot| slot % total)
                        .find(|slot| expected_mask & (1 << slot) == 0)
                        .unwrap_or(DONE);
                    let next = tasks.schedule(retire);
                    assert_eq!(
                        (next, tasks.current, tasks.retired, tasks.total),
                        (expected, expected, expected_mask, total)
                    );
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 1_966_082);
}
