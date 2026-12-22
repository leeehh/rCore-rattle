use crate::hal::trap::UserFrame;
use crate::kernel::syscall::{self, *};

struct Frame(u64, [usize; 32]);
impl UserFrame for Frame {
    fn read_reg(&self, slot: usize) -> usize {
        self.1[slot]
    }
    fn read_pc(&self) -> u64 {
        self.0
    }
    fn write_pc(&mut self, value: u64) {
        self.0 = value;
    }
}

#[test]
fn ecall() {
    let regs = std::array::from_fn(|i| i * 11);
    let mut frame = Frame(0x1032, regs);
    let (id, args) = syscall::prepare(&mut frame);
    assert_eq!((id, args), (regs[17], [regs[10], regs[11], regs[12]]));
    assert_eq!(frame.0, 0x1036);
    assert_eq!(frame.1, regs);
}

#[test]
fn numbers() {
    let abi = [
        (24, DUP),
        (29, CONNECT),
        (30, LISTEN),
        (31, ACCEPT),
        (56, OPEN),
        (57, CLOSE),
        (59, PIPE),
        (63, READ),
        (64, WRITE),
        (93, EXIT),
        (101, SLEEP),
        (124, YIELD),
        (129, KILL),
        (169, GET_TIME),
        (172, GETPID),
        (220, FORK),
        (221, EXEC),
        (260, WAITPID),
        (1000, THREAD_CREATE),
        (1001, GETTID),
        (1002, WAITTID),
        (1010, MUTEX_CREATE),
        (1011, MUTEX_LOCK),
        (1012, MUTEX_UNLOCK),
        (1020, SEMAPHORE_CREATE),
        (1021, SEMAPHORE_UP),
        (1022, SEMAPHORE_DOWN),
        (1030, CONDVAR_CREATE),
        (1031, CONDVAR_SIGNAL),
        (1032, CONDVAR_WAIT),
        (2000, FRAMEBUFFER),
        (2001, FRAMEBUFFER_FLUSH),
        (3000, EVENT_GET),
        (3001, KEY_PRESSED),
    ];
    for id in (0..=4096).chain([u64::MAX]) {
        let expected = abi.iter().find(|(n, _)| *n == id).map_or(0, |(_, op)| *op);
        assert_eq!(operation(id), expected, "syscall {id}");
    }
}
