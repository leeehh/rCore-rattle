use crate::hal::trap::Interrupts;
use crate::kernel::trap::{self, Mask};

#[derive(Default)]
struct Trace(Vec<&'static str>);

impl Interrupts for Trace {
    fn rearm(&mut self) {
        self.0.push("rearm");
    }
    fn wake_expired(&mut self) {
        self.0.push("drain");
    }
    fn preempt(&mut self) {
        self.0.push("preempt");
    }
    fn external(&mut self) {
        self.0.push("external");
    }
}

#[test]
fn modes() {
    for supervisor in [false, true] {
        for code in 0..=31 {
            let mut interrupt = Trace::default();
            let action = trap::dispatch(&mut interrupt, (1 << 63) | code, supervisor);
            let (expected, events): (_, &[&str]) = match (code, supervisor) {
                (5, false) => (trap::TIMER, &["rearm", "drain", "preempt"]),
                (5, true) => (trap::TIMER, &["rearm", "drain"]),
                (9, _) => (trap::EXTERNAL, &["external"]),
                _ => (trap::UNSUPPORTED, &[]),
            };
            assert_eq!(action, expected);
            assert_eq!(interrupt.0, events);

            let mut exception = Trace::default();
            let expected = match (code, supervisor) {
                (8, false) => trap::ECALL,
                (1 | 5 | 7 | 12 | 13 | 15, false) => trap::FAULT,
                (2, false) => trap::ILLEGAL,
                _ => trap::UNSUPPORTED,
            };
            assert_eq!(trap::dispatch(&mut exception, code, supervisor), expected);
            assert!(exception.0.is_empty());
        }
    }
}

#[test]
fn nested_mask() {
    for original in [false, true] {
        let mut mask = Mask {
            depth: 0,
            saved: !original,
        };
        trap::enter(&mut mask, original);
        for _ in 1..32 {
            trap::enter(&mut mask, false);
        }
        assert_eq!(mask.depth, 32);
        for _ in 1..32 {
            assert!(!trap::leave(&mut mask));
            assert_eq!(mask.saved, original);
        }
        assert_eq!(trap::leave(&mut mask), original);
        assert_eq!(mask.depth, 0);
    }
}
