use super::File;
use crate::platform::mm::UserBuffer;
use crate::platform::sync::UPIntrFreeCell;
use alloc::sync::{Arc, Weak};

use crate::platform::task::suspend_current_and_run_next;

pub struct Pipe {
    readable: bool,
    writable: bool,
    buffer: Arc<UPIntrFreeCell<PipeRingBuffer>>,
}

impl Pipe {
    pub fn read_end_with_buffer(buffer: Arc<UPIntrFreeCell<PipeRingBuffer>>) -> Self {
        Self {
            readable: true,
            writable: false,
            buffer,
        }
    }
    pub fn write_end_with_buffer(buffer: Arc<UPIntrFreeCell<PipeRingBuffer>>) -> Self {
        Self {
            readable: false,
            writable: true,
            buffer,
        }
    }
}

const RING_BUFFER_SIZE: usize = 32;

use crate::kernel::fs::pipe;

impl crate::hal::fs::Cells for [u8; RING_BUFFER_SIZE] {
    fn get(&self, i: u64) -> u8 {
        self[i as usize]
    }
    fn set(&mut self, i: u64, byte: u8) {
        self[i as usize] = byte;
    }
}

pub struct PipeRingBuffer {
    arr: [u8; RING_BUFFER_SIZE],
    ring: pipe::Ring,
    write_end: Option<Weak<Pipe>>,
}

impl PipeRingBuffer {
    pub fn new() -> Self {
        Self {
            arr: [0; RING_BUFFER_SIZE],
            ring: pipe::empty(),
            write_end: None,
        }
    }
    pub fn set_write_end(&mut self, write_end: &Arc<Pipe>) {
        self.write_end = Some(Arc::downgrade(write_end));
    }
    pub fn write_byte(&mut self, byte: u8) {
        pipe::push(&mut self.ring, &mut self.arr, byte);
    }
    pub fn read_byte(&mut self) -> u8 {
        pipe::pop(&mut self.ring, &self.arr)
    }
    pub fn available_read(&self) -> usize {
        self.ring.used as usize
    }
    pub fn available_write(&self) -> usize {
        RING_BUFFER_SIZE - self.available_read()
    }
    pub fn all_write_ends_closed(&self) -> bool {
        self.write_end.as_ref().unwrap().upgrade().is_none()
    }
}

/// Return (read_end, write_end)
pub fn make_pipe() -> (Arc<Pipe>, Arc<Pipe>) {
    let buffer = Arc::new(unsafe { UPIntrFreeCell::new(PipeRingBuffer::new()) });
    let read_end = Arc::new(Pipe::read_end_with_buffer(buffer.clone()));
    let write_end = Arc::new(Pipe::write_end_with_buffer(buffer.clone()));
    buffer.exclusive_access().set_write_end(&write_end);
    (read_end, write_end)
}

impl File for Pipe {
    fn readable(&self) -> bool {
        self.readable
    }
    fn writable(&self) -> bool {
        self.writable
    }
    fn read(&self, buf: UserBuffer) -> usize {
        assert!(self.readable());
        let want_to_read = buf.len();
        let mut buf_iter = buf.into_iter();
        let mut already_read = 0usize;
        loop {
            let mut ring_buffer = self.buffer.exclusive_access();
            let loop_read = ring_buffer.available_read();
            let alive = loop_read != 0 || !ring_buffer.all_write_ends_closed();
            let action = pipe::choice(
                false,
                ring_buffer.ring.used,
                alive,
                (want_to_read - already_read) as u64,
            );
            if action == pipe::DONE {
                return already_read;
            }
            if action == pipe::WAIT {
                drop(ring_buffer);
                suspend_current_and_run_next();
                continue;
            }
            for _ in 0..loop_read {
                if let Some(byte_ref) = buf_iter.next() {
                    unsafe {
                        *byte_ref = ring_buffer.read_byte();
                    }
                    already_read += 1;
                    if already_read == want_to_read {
                        return want_to_read;
                    }
                } else {
                    return already_read;
                }
            }
        }
    }
    fn write(&self, buf: UserBuffer) -> usize {
        assert!(self.writable());
        let want_to_write = buf.len();
        let mut buf_iter = buf.into_iter();
        let mut already_write = 0usize;
        loop {
            let mut ring_buffer = self.buffer.exclusive_access();
            let loop_write = ring_buffer.available_write();
            let action = pipe::choice(
                true,
                ring_buffer.ring.used,
                true,
                (want_to_write - already_write) as u64,
            );
            if action == pipe::DONE {
                return already_write;
            }
            if action == pipe::WAIT {
                drop(ring_buffer);
                suspend_current_and_run_next();
                continue;
            }
            // write at most loop_write bytes
            for _ in 0..loop_write {
                if let Some(byte_ref) = buf_iter.next() {
                    ring_buffer.write_byte(unsafe { *byte_ref });
                    already_write += 1;
                    if already_write == want_to_write {
                        return want_to_write;
                    }
                } else {
                    return already_write;
                }
            }
        }
    }
}
