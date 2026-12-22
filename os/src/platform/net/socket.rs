use alloc::collections::VecDeque;
use alloc::vec::Vec;
use lazy_static::lazy_static;
use lose_net_stack::IPv4;

use crate::hal::net::Rows;
use crate::kernel::net;
use crate::platform::fifo;
use crate::platform::sync::UPIntrFreeCell;

// Both transports use this table and the same endpoint lookup.
pub struct Socket {
    pub raddr: IPv4,                // remote address
    pub lport: u16,                 // local port
    pub rport: u16,                 // remote port
    pub buffers: VecDeque<Vec<u8>>, // FIFO of whole packets
    pub seq: u32,
    pub ack: u32,
}

lazy_static! {
    static ref SOCKET_TABLE: UPIntrFreeCell<Vec<Option<Socket>>> =
        unsafe { UPIntrFreeCell::new(Vec::new()) };
}

/// get the seq and ack by socket index
pub fn get_s_a_by_index(index: usize) -> Option<(u32, u32)> {
    let socket_table = SOCKET_TABLE.exclusive_access();

    assert!(index < socket_table.len());

    socket_table.get(index).map_or(None, |x| match x {
        Some(x) => Some((x.seq, x.ack)),
        None => None,
    })
}

pub fn set_s_a_by_index(index: usize, seq: u32, ack: u32) {
    let mut socket_table = SOCKET_TABLE.exclusive_access();

    assert!(socket_table.len() > index);
    assert!(socket_table[index].is_some());

    let sock = socket_table[index].as_mut().unwrap();

    sock.ack = ack;
    sock.seq = seq;
}

impl Rows for Vec<Option<Socket>> {
    fn length(&self) -> u64 {
        self.len() as u64
    }

    fn row(&self, index: u64) -> (u8, u32, u16, u16) {
        match &self[index as usize] {
            Some(s) => net::endpoint(s.raddr.to_u32(), s.lport, s.rport),
            None => net::vacant(),
        }
    }
}

pub fn get_socket(raddr: IPv4, lport: u16, rport: u16) -> Option<usize> {
    let table = SOCKET_TABLE.exclusive_access();
    let key = net::endpoint(raddr.to_u32(), lport, rport);
    let index = net::first(&*table, key) as usize;
    (index < table.len()).then_some(index)
}

pub fn add_socket(raddr: IPv4, lport: u16, rport: u16) -> Option<usize> {
    if get_socket(raddr, lport, rport).is_some() {
        return None;
    }
    let mut socket_table = SOCKET_TABLE.exclusive_access();
    let index = net::first(&*socket_table, net::vacant()) as usize;
    let socket = Socket {
        raddr,
        lport,
        rport,
        buffers: VecDeque::new(),
        seq: 0,
        ack: 0,
    };

    if index == socket_table.len() {
        socket_table.push(Some(socket));
    } else {
        socket_table[index] = Some(socket);
    }
    Some(index)
}

pub fn remove_socket(index: usize) {
    let mut socket_table = SOCKET_TABLE.exclusive_access();

    assert!(socket_table.len() > index);

    socket_table[index] = None;
}

pub fn push_data(index: usize, data: Vec<u8>) {
    let mut table = SOCKET_TABLE.exclusive_access();
    fifo::push(&mut table[index].as_mut().unwrap().buffers, data);
}

pub fn pop_data(index: usize) -> Option<Vec<u8>> {
    let mut table = SOCKET_TABLE.exclusive_access();
    fifo::pop(&mut table[index].as_mut().unwrap().buffers)
}
