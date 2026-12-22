use crate::hal::timer::Alarms;
use crate::kernel::timer;
use std::{cmp::Reverse, collections::BinaryHeap};

#[test]
fn dynamic_frequency() {
    for frequency in [1_000, 1_999, 10_000_000, 12_500_000, 33_333_333] {
        let ticks = frequency * 3 + 17;
        assert_eq!(timer::millis(ticks, frequency), ticks / (frequency / 1000));
        assert_eq!(timer::deadline(ticks, frequency), ticks + frequency / 100);
    }
}

#[derive(Default)]
struct Heap {
    pending: BinaryHeap<Reverse<(u64, u8)>>,
    woken: Vec<u8>,
}

impl Alarms for Heap {
    fn len(&self) -> u64 {
        self.pending.len() as u64
    }
    fn earliest(&self) -> u64 {
        self.pending.peek().unwrap().0.0
    }
    fn wake_first(&mut self) {
        self.woken.push(self.pending.pop().unwrap().0.1);
    }
}

#[test]
fn same_deadline() {
    let mut heap = Heap::default();
    for pair in [(21, 3), (20, 2), (10, 1), (20, 4)] {
        heap.pending.push(Reverse(pair));
    }
    timer::drain(&mut heap, 20);
    assert_eq!(heap.woken, [1, 2, 4]);
    assert_eq!(heap.len(), 1);
    timer::drain(&mut heap, 20);
    assert_eq!(heap.woken.len(), 3);
    timer::drain(&mut heap, 21);
    assert_eq!(heap.woken.last(), Some(&3));
    assert_eq!(heap.len(), 0);
}
