//! Host witnesses for the same byte, FD and continuation operations as RV64.
use crate::hal::{
    fs::{Cells, Table},
    walk::{PhysMem, UserBytes},
};
use crate::kernel::fs::{fd, pipe};
use std::collections::VecDeque;

impl Cells for [u8; 32] {
    fn get(&self, index: u64) -> u8 {
        self[index as usize]
    }
    fn set(&mut self, index: u64, byte: u8) {
        self[index as usize] = byte;
    }
}

#[test]
fn ring_fifo() {
    let mut cells = [0; 32];
    for head in 0..32 {
        let mut ring = pipe::empty();
        ring.head = head;
        let mut fifo = VecDeque::new();
        for i in 0..=255u8 {
            if ring.used == 32 {
                assert_eq!(pipe::choice(true, ring.used, true, 1), pipe::WAIT);
                assert_eq!(pipe::pop(&mut ring, &cells), fifo.pop_front().unwrap());
            }
            pipe::push(&mut ring, &mut cells, i);
            fifo.push_back(i);
            assert_eq!(ring.used as usize, fifo.len());
        }
        while let Some(byte) = fifo.pop_front() {
            assert_eq!(pipe::pop(&mut ring, &cells), byte);
        }
        assert_eq!((ring.used, ring.head), (0, head));
    }
}

struct Tree(bool);
impl PhysMem for Tree {
    fn read_pte(&self, page: u64, i: u64) -> u64 {
        match (page, i) {
            (1, 0) => 2049,
            (2, 0) => 3073,
            (3, 0) => 0x2017,
            (3, 1) if self.0 => 0x5017,
            (3, 1) => 0x5013,
            _ => 0,
        }
    }
}

// Only the 8 final bytes of page 8 and the first 8 of page 20 are used.
struct Bytes([u8; 16]);
fn offset(pa: u64) -> usize {
    match pa {
        0x8ff8..=0x8fff => (pa - 0x8ff8) as usize,
        0x14000..=0x14007 => (pa - 0x14000 + 8) as usize,
        _ => panic!("unmapped test byte {pa:#x}"),
    }
}
impl UserBytes for Bytes {
    fn read_user_byte(&self, pa: u64) -> u8 {
        self.0[offset(pa)]
    }
    fn write_user_byte(&mut self, pa: u64, byte: u8) {
        self.0[offset(pa)] = byte;
    }
    fn sample_us(&self) -> u64 {
        unreachable!()
    }
    fn copy_le(&mut self, dst: u64, off: u64, n: u64, a: u64, b: u64) {
        let pair = [a.to_le_bytes(), b.to_le_bytes()].concat();
        for i in 0..n {
            self.write_user_byte(dst + i, pair[(off + i) as usize]);
        }
    }
}

#[test]
fn backpressure_and_drain() {
    assert!(!pipe::admit(&Tree(true), 1, 4088, 16, false, true));
    assert!(!pipe::admit(&Tree(false), 1, 4088, 16, false, false));
    assert!(pipe::admit(&Tree(false), 1, 4088, 16, true, true));
    assert!(!pipe::admit(&Tree(true), 1, u64::MAX, 2, true, true));
    let mut cells = [0; 32];
    let mut ring = pipe::empty();
    let mut bytes = Bytes([0; 16]);
    let ports =
        |writing, alive, done, ring: &mut pipe::Ring, cells: &mut [u8; 32], bytes: &mut Bytes| {
            pipe::step(
                &Tree(true),
                bytes,
                1,
                4088,
                16,
                done,
                writing,
                alive,
                ring,
                cells,
            )
        };
    assert_eq!(
        ports(false, true, 0, &mut ring, &mut cells, &mut bytes),
        (pipe::WAIT, 0)
    );
    for i in 0..32 {
        pipe::push(&mut ring, &mut cells, i);
    }
    assert_eq!(
        ports(true, true, 7, &mut ring, &mut cells, &mut bytes),
        (pipe::WAIT, 7)
    );
    assert_eq!(
        ports(false, true, 0, &mut ring, &mut cells, &mut bytes),
        (pipe::MOVE, 1)
    );
    bytes.0[7] = 133;
    assert_eq!(
        ports(true, true, 7, &mut ring, &mut cells, &mut bytes),
        (pipe::MOVE, 8)
    );
    for i in 1..31 {
        assert_eq!(pipe::pop(&mut ring, &cells), i);
    }
    assert_eq!(
        ports(false, false, 7, &mut ring, &mut cells, &mut bytes),
        (pipe::MOVE, 8)
    );
    assert_eq!(
        pipe::step(
            &Tree(false),
            &mut bytes,
            1,
            4088,
            16,
            8,
            false,
            false,
            &mut ring,
            &mut cells
        ),
        (pipe::FAULT, 8)
    );
    assert_eq!(ring.used, 1);
    assert_eq!(
        ports(false, false, 8, &mut ring, &mut cells, &mut bytes),
        (pipe::MOVE, 9)
    );
    assert_eq!(&bytes.0[7..=8], &[31, 133]);
    assert_eq!(
        ports(false, false, 9, &mut ring, &mut cells, &mut bytes),
        (pipe::DONE, 9)
    );
    assert_eq!(
        ports(false, false, 0, &mut ring, &mut cells, &mut bytes),
        (pipe::DONE, 0)
    );
    assert_eq!(pipe::choice(false, 0, true, 0), pipe::WAIT);
    assert_eq!(pipe::choice(true, 32, true, 0), pipe::WAIT);
}

struct Slots(Vec<u64>, VecDeque<u64>);
impl Table for Slots {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn occupied(&self, i: u64) -> bool {
        self.0[i as usize] != 0
    }
    fn install(&mut self, i: u64) {
        if i == self.len() {
            self.0.push(0);
        }
        assert!(!self.occupied(i));
        self.0[i as usize] = self.1.pop_front().unwrap();
    }
    fn remove(&mut self, i: u64) {
        self.0[i as usize] = 0;
    }
    fn clear(&mut self) {
        self.0.clear();
    }
}

#[test]
fn descriptor_pair() {
    let mut table = Slots(vec![1, 0, 2, 0, 4], [7, 8].into());
    let mut bytes = Bytes([0xff; 16]);
    for va in [4088, u64::MAX] {
        assert!(!pipe::create(&Tree(false), &mut bytes, 1, va, &mut table).0);
        assert_eq!(bytes.0, [0xff; 16]);
        assert_eq!(table.0, [1, 0, 2, 0, 4]);
    }
    assert_eq!(
        pipe::create(&Tree(true), &mut bytes, 1, 4088, &mut table),
        (true, 1, 3)
    );
    assert_eq!(
        bytes.0.as_slice(),
        [1u64.to_le_bytes(), 3u64.to_le_bytes()].concat()
    );
    assert_eq!(table.0, [1, 7, 2, 8, 4]);
    assert!(fd::close(&mut table, 0));
    assert_eq!(fd::duplicate(&mut table, 0), u64::MAX);
    assert_eq!(fd::duplicate(&mut table, 5), u64::MAX);
    table.1.push_back(table.0[3]);
    assert_eq!(fd::duplicate(&mut table, 3), 0);
    assert!(fd::close(&mut table, 3));
    assert_eq!(table.0, [8, 7, 2, 0, 4]);
}
