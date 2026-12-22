use crate::hal::fifo::Inbox;
use crate::kernel::fifo;
use alloc::collections::VecDeque;

struct Transfer<'a, T> {
    items: &'a mut VecDeque<T>,
    staged: Option<T>,
}

impl<T> Inbox for Transfer<'_, T> {
    fn length(&self) -> u64 {
        self.items.len() as u64
    }
    fn insert(&mut self, index: u64) {
        self.items
            .insert(index as usize, self.staged.take().unwrap());
    }
    fn take(&mut self, index: u64) {
        self.staged = self.items.remove(index as usize);
    }
}

pub fn push<T>(items: &mut VecDeque<T>, item: T) {
    fifo::enqueue(&mut Transfer {
        items,
        staged: Some(item),
    });
}

pub fn pop<T>(items: &mut VecDeque<T>) -> Option<T> {
    let mut port = Transfer {
        items,
        staged: None,
    };
    if fifo::dequeue(&mut port) {
        port.staged
    } else {
        None
    }
}
