use crate::hal::fifo::Inbox;
use crate::hal::net::Rows;
use crate::kernel::net;
use std::collections::VecDeque;

struct Table(Vec<(u8, u32, u16, u16)>);

impl Rows for Table {
    fn length(&self) -> u64 {
        self.0.len() as u64
    }
    fn row(&self, index: u64) -> (u8, u32, u16, u16) {
        self.0[index as usize]
    }
}

#[test]
fn lookup_and_accept() {
    let key = net::endpoint(0, 0, 0);
    let mut table = Table(vec![
        net::endpoint(1, 0, 0),
        net::endpoint(0, 1, 0),
        net::endpoint(0, 0, 1),
        net::vacant(),
        key,
        net::vacant(),
    ]);
    assert_eq!(net::first(&table, key), 4);
    assert_eq!(net::first(&table, net::vacant()), 3);
    assert_eq!(net::first(&table, net::endpoint(1, 1, 1)), 6);
    let mut armed = true;
    table.0[1] = net::listener(80, false);
    table.0[3] = net::listener(80, armed);
    table.0[5] = net::listener(80, true);
    assert_eq!(net::first(&table, net::listener(80, true)), 3);
    assert!(net::claim(&mut armed));
    assert!(!net::claim(&mut armed));
    table.0[3] = net::listener(80, armed);
    assert_eq!(net::first(&table, net::listener(80, true)), 5);
}

#[test]
fn tcp_actions() {
    for bits in 0..16 {
        let action = net::tcp(bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits >> 3);
        let expected = match bits {
            4 => net::IGNORE,
            0 | 8 | 12 => net::DELIVER,
            2 | 6 | 10 | 14 => net::FINISH,
            _ => net::ACCEPT,
        };
        assert_eq!(action, expected);
    }
}

struct Queue {
    items: VecDeque<usize>,
    packet: usize,
}
impl Inbox for Queue {
    fn length(&self) -> u64 {
        self.items.len() as u64
    }
    fn insert(&mut self, index: u64) {
        self.items.insert(index as usize, self.packet);
    }
    fn take(&mut self, index: u64) {
        self.packet = self.items.remove(index as usize).unwrap();
    }
}

#[test]
fn packet_order() {
    let mut queue = Queue {
        items: VecDeque::new(),
        packet: 0,
    };
    for i in 0..64 {
        queue.packet = i;
        crate::kernel::fifo::enqueue(&mut queue);
    }
    for i in 0..64 {
        assert!(crate::kernel::fifo::dequeue(&mut queue));
        assert_eq!(queue.packet, i);
    }
    assert!(!crate::kernel::fifo::dequeue(&mut queue));
    assert_eq!(queue.packet, 63);
}

#[test]
fn scatter_boundary() {
    for size in [0, 1, 1024, u64::MAX] {
        for a in [0, 1, 4095, 4096, u64::MAX] {
            for b in [0, 2, 512, u64::MAX] {
                let cursor = net::fragment(size, 0, a);
                assert_eq!(
                    net::fragment(size, cursor, b),
                    size.min(a.saturating_add(b))
                );
            }
        }
    }
}
