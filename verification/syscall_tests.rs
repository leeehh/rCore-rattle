//! Execute the shared trap decoder and syscall bodies without RV64 hardware.
use crate::hal::syscall::SyscallPort;
use crate::kernel::trap::{self, TrapContext};

#[derive(Debug, PartialEq)]
enum Event {
    Idle,
    WriteLog,
    Output(u64, u64),
    Exit(i32),
    Yield,
    Time(u64, u64, u64),
    TraceLog,
    Read(u64),
    Write(u64, u8),
}

pub(super) struct Port {
    counts: [u64; 411],
    ticks: u64,
    event: Event,
    bytes: [u8; 32],
}

impl Port {
    pub(super) fn reset_event(&mut self) {
        self.event = Event::Idle;
    }
    pub(super) fn new(ticks: u64) -> Self {
        Self {
            counts: [0; 411],
            ticks,
            event: Event::Idle,
            bytes: [0xa5; 32],
        }
    }
}

impl SyscallPort for Port {
    fn read_count(&self, id: u64) -> u64 {
        self.counts[id as usize]
    }
    fn write_count(&mut self, id: u64, value: u64) {
        assert_eq!(self.event, Event::Idle);
        self.counts[id as usize] = value;
    }
    fn trace_write(&mut self) {
        self.event = Event::WriteLog;
    }
    fn write_user(&mut self, address: u64, len: u64) {
        assert_eq!(self.event, Event::WriteLog);
        self.event = Event::Output(address, len);
    }
    fn report_exit(&mut self, code: i32) {
        self.event = Event::Exit(code);
    }
    fn report_yield(&mut self) {
        self.event = Event::Yield;
    }
    fn read_ticks(&self) -> u64 {
        self.ticks
    }
    fn write_time(&mut self, address: u64, sec: u64, usec: u64) {
        self.event = Event::Time(address, sec, usec);
    }
    fn trace_request(&mut self) {
        self.event = Event::TraceLog;
    }
    fn read_byte(&mut self, address: u64) -> u8 {
        assert_eq!(self.event, Event::TraceLog);
        self.event = Event::Read(address);
        self.bytes[address as usize]
    }
    fn write_byte(&mut self, address: u64, byte: u8) {
        assert_eq!(self.event, Event::TraceLog);
        self.event = Event::Write(address, byte);
        self.bytes[address as usize] = byte;
    }
}

fn frame(id: u64, a0: u64, a1: u64, a2: u64) -> TrapContext {
    let mut cx = TrapContext::app_init_context(0x8040_0000, 0x8042_0000, 0x120);
    cx.a7 = id;
    cx.a0 = a0;
    cx.a1 = a1;
    cx.a2 = a2;
    cx.x0_x1 = [0, 1];
    cx.x3_x9 = [3; 7];
    cx.a3_a6 = [13; 4];
    cx.x18_x31 = [18; 14];
    cx
}

#[test]
fn trap_matrix() {
    use Event::*;
    const INTERRUPT: u64 = 1 << 63;
    const DATA: u64 = 0x0123_4567_89ab_cdef;
    for cause in [
        8,
        7,
        15,
        2,
        5,
        INTERRUPT | 5,
        INTERRUPT | 7,
        INTERRUPT | 8,
        u64::MAX,
    ] {
        for id in [0, 64, 93, 124, 169, 409, 410, 411, u64::MAX] {
            for a0 in [0, 1, 2, 3, 0xffff_ffff_8000_0001] {
                let mut port = Port::new(23_456_789);
                let mut cx = frame(id, a0, 12, DATA);
                let mut counts = [0; 411];
                if cause == 8 && id < 411 {
                    counts[id as usize] = 1;
                }
                let (action, event, reply) = match (cause, id, a0) {
                    (8, 64, 1) => (trap::WRITE, Output(12, DATA), DATA),
                    (8, 64, _) => (trap::BAD_FD, WriteLog, a0),
                    (8, 93, _) => (trap::EXIT, Exit(a0 as i32), a0),
                    (8, 124, _) => (trap::YIELD, Yield, a0),
                    (8, 169, _) => (trap::TIME, Time(a0, 2, 345_678), 0),
                    (8, 410, 0) => (trap::TRACE, Read(12), 0xa5),
                    (8, 410, 1) => (trap::TRACE, Write(12, 0xef), 0),
                    (8, 410, 2) => (trap::TRACE, TraceLog, 0),
                    (8, 410, _) => (trap::TRACE, TraceLog, u64::MAX),
                    (8, _, _) => (trap::UNKNOWN_SYSCALL, Idle, a0),
                    (7 | 15, _, _) => (trap::STORE, Idle, a0),
                    (2, _, _) => (trap::ILLEGAL, Idle, a0),
                    (0x8000_0000_0000_0005, _, _) => (trap::TIMER, Idle, a0),
                    _ => (trap::UNSUPPORTED, Idle, a0),
                };
                assert_eq!(trap::handle(&mut port, &mut cx, cause), action);
                assert_eq!(port.event, event);
                assert_eq!(port.counts, counts);
                assert_eq!(cx.a0, reply);
                if action == trap::YIELD {
                    trap::resume_yield(&mut cx);
                    assert_eq!(cx.a0, 0);
                }
                assert_eq!(cx.sepc, if cause == 8 { 0x8040_0004 } else { 0x8040_0000 });
                assert_eq!((cx.a7, cx.a1, cx.a2), (id, 12, DATA));
                assert_eq!((cx.sstatus, cx.sp), (0x20, 0x8042_0000));
                assert_eq!(cx.x0_x1, [0, 1]);
                assert_eq!(cx.x3_x9, [3; 7]);
                assert_eq!(cx.a3_a6, [13; 4]);
                assert_eq!(cx.x18_x31, [18; 14]);
            }
        }
    }
}

fn trace(port: &mut Port, request: u64, address: u64, data: u64) -> u64 {
    let mut cx = frame(410, request, address, data);
    port.event = Event::Idle;
    assert_eq!(trap::handle(port, &mut cx, 8), trap::TRACE);
    cx.a0
}

#[test]
fn trace_bytes_and_rows() {
    let mut first = Port::new(0);
    let mut second = Port::new(0);
    first.counts[64] = 17;
    assert_eq!(trace(&mut first, 1, 8, 0xaffe), 0);
    assert_eq!(trace(&mut first, 0, 8, 0), 0xfe);
    assert_eq!(trace(&mut first, 2, 64, 0), 17);
    assert_eq!(trace(&mut first, 2, 410, 0), 4);
    assert_eq!(trace(&mut second, 2, 410, 0), 1);
    assert_eq!(trace(&mut second, 2, 64, 0), 0);
    assert_eq!(trace(&mut first, 2, 411, 0), 0);
    assert_eq!(trace(&mut first, 2, u64::MAX, 0), 0);
    assert_eq!(trace(&mut first, 3, u64::MAX, 0), u64::MAX);
    let mut expected = [0xa5; 32];
    expected[8] = 0xfe;
    assert_eq!(first.bytes, expected);
    first.counts[410] = u64::MAX;
    assert_eq!(trace(&mut first, 2, 410, 0), 0);
    assert_eq!(trace(&mut first, 2, 410, 0), 1);
}

#[test]
fn clock_boundaries() {
    for ticks in [0, 9, 10, 9_999_999, 10_000_000, 10_000_009, u64::MAX] {
        let mut port = Port::new(ticks);
        let mut cx = frame(169, 8, 999, 999);
        assert_eq!(trap::handle(&mut port, &mut cx, 8), trap::TIME);
        let us = (u128::from(ticks) * 1_000_000 / 10_000_000) as u64;
        assert_eq!(port.event, Event::Time(8, us / 1_000_000, us % 1_000_000));
        assert_eq!(cx.a0, 0);
    }
}
