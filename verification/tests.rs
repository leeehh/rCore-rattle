//! Run the kernel's production control flow against an observable host device.
#[path = "../os/src/hal/mod.rs"]
mod hal;
#[macro_use]
#[path = "../os/src/kernel/mod.rs"]
mod kernel;

use core::fmt::Arguments;
use hal::{Layout, Platform};
use kernel::{boot, bss, exit, logging};
use platform::print as print_global;

type Exit = ();

// The default console is available before a kernel port has been selected.
mod platform {
    use super::Arguments;
    use std::cell::RefCell;

    thread_local! {
        static OUTPUT: RefCell<String> = const { RefCell::new(String::new()) };
    }

    pub fn print(args: Arguments<'_>) {
        let text = args.to_string();
        OUTPUT.with_borrow_mut(|output| output.push_str(&text));
    }

    pub fn take_output() -> String {
        OUTPUT.take()
    }
}

#[test]
fn console_before_init() {
    print!("early console ");
    print!("#{}", 1);
    println!();
    println!("hello");
    println!("address {:#x} {:02}", 42, 7);
    assert_eq!(
        platform::take_output(),
        "early console #1\nhello\naddress 0x2a 07\n"
    );
}

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Write(u64, u8),
    Init(u8),
    Print(String),
    InstallTrap,
    ReadTable,
    Panic,
    Exit(u32),
}

struct Recorder {
    bss: (u64, u64),
    memory: Vec<u8>,
    events: Vec<Event>,
}

impl Recorder {
    fn new(start: u64, end: u64) -> Self {
        let size = usize::try_from(end - start).unwrap();
        Self {
            bss: (start, end),
            // Keep a guard byte at either end, even for an empty range.
            memory: vec![0xa5; size + 2],
            events: Vec::new(),
        }
    }

    fn assert_cleared(&self) {
        let (first, rest) = self.memory.split_first().unwrap();
        let (last, body) = rest.split_last().unwrap();
        assert_eq!((*first, *last), (0xa5, 0xa5));
        assert!(
            body.iter().all(|&b| b == 0),
            "BSS still contains nonzero bytes"
        );
    }
}

impl Platform for Recorder {
    fn write(&mut self, address: u64, value: u8) {
        let offset = usize::try_from(address.checked_sub(self.bss.0).unwrap()).unwrap();
        self.memory[1 + offset] = value;
        self.events.push(Event::Write(address, value));
    }

    fn init_log(&mut self, ceiling: u8) {
        self.assert_cleared();
        self.events.push(Event::Init(ceiling));
    }

    fn layout(&self) -> Layout {
        // Distinct endpoints expose swapped ranges and reversed stack bounds.
        Layout {
            text: (0x1000, 0x1abc),
            rodata: (0x2000, 0x2def),
            data: (0x3000, 0x30ff),
            stack: (0x4000, 0x7ff0),
            bss: self.bss,
        }
    }

    fn print(&mut self, args: Arguments<'_>) {
        let text = args.to_string();
        if let Some(Event::Print(output)) = self.events.last_mut() {
            output.push_str(&text);
        } else {
            self.events.push(Event::Print(text));
        }
    }

    fn init_trap(&mut self) {
        self.events.push(Event::InstallTrap);
    }

    fn init_batch(&mut self) -> u64 {
        self.events.push(Event::ReadTable);
        7
    }

    fn report_panic(&mut self) {
        self.events.push(Event::Panic);
    }

    fn request_exit(&mut self, command: u32) {
        self.events.push(Event::Exit(command));
    }
}

#[test]
fn exit_codes() {
    for upper in [0u32, 1, 0xffff] {
        for lower in 0..=0xffff {
            let code = upper * 65536 + lower;
            let encoded = lower * 65536 + 0x3333;
            assert_eq!(exit::encode(code), encoded);
            let expected = match code {
                0x5555 | 0x13333 | 0x7777 => code,
                _ => encoded,
            };
            assert_eq!(exit::exit_word(code), expected);
        }
    }
}

#[test]
fn clear_every_byte_once() {
    for start in 0..=256 {
        for end in 0..=256 {
            let addresses = (0..bss::clear_len(start, end)).map(|i| bss::byte_at(start, end, i));
            assert!(addresses.eq(start..end));
            if start <= end {
                let mut port = Recorder::new(start, end);
                bss::clear(&mut port, start, end);
                port.assert_cleared();
                assert!(port
                    .events
                    .into_iter()
                    .eq((start..end).map(|i| Event::Write(i, 0))));
            }
        }
    }
}

#[test]
fn extreme_bounds() {
    let bounds = [0, 1, 0x8021_4000, 0x8021_5000, u64::MAX - 1, u64::MAX];
    for start in bounds {
        for end in bounds {
            let len = end.saturating_sub(start);
            assert_eq!(bss::clear_len(start, end), len);
            for i in [0, 1, len.saturating_sub(1), len, u64::MAX] {
                let address = start.checked_add(i).filter(|&a| a < end).unwrap_or(end);
                assert_eq!(bss::byte_at(start, end, i), address);
            }
        }
    }
}

#[test]
fn normal_boot() {
    use Event::*;
    for ceiling in 0..=5 {
        let visible = (1..=5)
            .rev()
            .filter(|&level| logging::enabled(level, ceiling));
        assert!(visible.eq((1..=ceiling).rev()));

        for (start, end) in [(0, 0), (0x8000, 0x9000), (u64::MAX - 2, u64::MAX)] {
            let mut port = Recorder::new(start, end);
            let batch = boot::run(&mut port, start, end, ceiling);
            assert_eq!((batch.next, batch.total, batch.phase), (0, 7, 0));
            let (writes, output) = port.events.split_at(usize::try_from(end - start).unwrap());
            for (write, address) in writes.iter().zip(start..end) {
                assert_eq!(*write, Write(address, 0));
            }
            let bss = format!("\x1b[31m[ERROR] [kernel] .bss [{start:#x}, {end:#x})\x1b[0m\n");
            let logs = [
                "\x1b[90m[TRACE] [kernel] .text [0x1000, 0x1abc)\x1b[0m\n",
                "\x1b[32m[DEBUG] [kernel] .rodata [0x2000, 0x2def)\x1b[0m\n",
                "\x1b[34m[ INFO] [kernel] .data [0x3000, 0x30ff)\x1b[0m\n",
                "\x1b[93m[ WARN] [kernel] boot_stack top=bottom=0x7ff0, lower_bound=0x4000\x1b[0m\n",
                &bss,
            ];
            let mut text = String::from("[kernel] Hello, world!\n");
            for line in &logs[5 - usize::from(ceiling)..] {
                text.push_str(line);
            }
            let expected = [Init(ceiling), Print(text), InstallTrap, ReadTable];
            assert_eq!(output, expected, "ceiling={ceiling}");
            port.assert_cleared();
        }
    }
}

#[test]
fn panic_before_logger_init() {
    let mut port = Recorder::new(0, 8);
    kernel::panic::fail(&mut port);
    assert_eq!(port.events, [Event::Panic, Event::Exit(0x13333)]);
    assert_eq!(port.memory, [0xa5; 10]);
}

use kernel::trap::{self, TrapContext};
use std::mem::{offset_of, size_of};
#[derive(Eq, Debug, PartialEq)]
enum Effect {
    Idle,
    Trace,
    Write(u64, u64),
    Exit(i32),
}

impl hal::syscall::SyscallPort for Effect {
    fn trace_write(&mut self) {
        assert_eq!(*self, Self::Idle);
        *self = Self::Trace;
    }
    fn write_user(&mut self, address: u64, len: u64) {
        assert_eq!(*self, Self::Trace);
        *self = Self::Write(address, len);
    }
    fn report_exit(&mut self, code: i32) {
        assert_eq!(*self, Self::Idle);
        *self = Self::Exit(code);
    }
}

#[test]
fn initial_frame() {
    assert_eq!(size_of::<TrapContext>(), 34 * 8);
    for (slot, offset) in [
        (2, offset_of!(TrapContext, sp)),
        (10, offset_of!(TrapContext, a0)),
        (11, offset_of!(TrapContext, a1)),
        (12, offset_of!(TrapContext, a2)),
        (17, offset_of!(TrapContext, a7)),
        (32, offset_of!(TrapContext, sstatus)),
        (33, offset_of!(TrapContext, sepc)),
    ] {
        assert_eq!(slot * 8, offset);
    }
    let frame = TrapContext::app_init_context(0x80400000, 0x90000000, u64::MAX);
    // SAFETY: repr(C), all fields are arrays of u64 or u64. No padding.
    let words = unsafe { std::mem::transmute::<TrapContext, [u64; 34]>(frame) };
    for i in 0..34 {
        assert_eq!(
            words[i],
            match i {
                2 => 0x90000000,
                32 => u64::MAX & !0x100,
                33 => 0x80400000,
                _ => 0,
            }
        );
    }
}

#[test]
fn trap_matrix() {
    for cause in [0, 2, 7, 8, 9, 13, 15, 0x8000000000000008, u64::MAX] {
        for id in [64, 93, 1, 0, u64::MAX] {
            for a0 in [
                0,
                1,
                2,
                0x7fffffff,
                0x80000000,
                0xffffffff,
                u64::MAX,
                0x1_00000001,
            ] {
                for len in [0, 1, 300, u64::MAX] {
                    let mut words: [u64; 34] = std::array::from_fn(|i| 0x42 + i as u64);
                    words[10] = a0;
                    words[12] = len;
                    words[17] = id;
                    // SAFETY: every bit pattern in these 34 words is valid.
                    let mut cx = unsafe { std::mem::transmute::<[u64; 34], TrapContext>(words) };
                    let mut port = Effect::Idle;
                    let action = trap::handle(&mut port, &mut cx, cause);
                    let mut expected = Effect::Idle;
                    let want = match cause {
                        2 => 3,
                        7 | 15 => 2,
                        8 => {
                            words[33] += 4;
                            match id {
                                64 if a0 == 1 => {
                                    words[10] = len;
                                    expected = Effect::Write(words[11], len);
                                    0
                                }
                                64 => {
                                    expected = Effect::Trace;
                                    6
                                }
                                93 => {
                                    expected = Effect::Exit(a0 as i32);
                                    1
                                }
                                _ => 5,
                            }
                        }
                        _ => 4,
                    };
                    assert_eq!(action, want);
                    assert_eq!(port, expected);
                    assert_eq!(
                        unsafe { std::mem::transmute::<TrapContext, [u64; 34]>(cx) },
                        words
                    );
                }
            }
        }
    }
}

#[derive(Default)]
struct Launches {
    ids: Vec<u64>,
    complete: Option<u32>,
}

impl hal::batch::Launcher for Launches {
    fn install(&mut self, id: u64) {
        assert!(self.complete.is_none());
        self.ids.push(id);
    }

    fn complete(&mut self, word: u32) {
        assert_eq!(self.complete.replace(word), None);
    }
}

#[test]
fn batch_sequence() {
    use kernel::batch::{Batch, RUNNING, WAITING};
    for n in 0..=16 {
        let mut batch = Batch::new(n);
        let mut launches = Launches::default();
        for id in 0..n {
            assert!(batch.dispatch(&mut launches));
            assert_eq!((batch.next, batch.phase), (id + 1, RUNNING));
            assert_eq!(launches.ids.last(), Some(&id));
            let mut cx = TrapContext::app_init_context(0x80400000, 0x90000000, 0);
            for i in 0..3 {
                cx.a7 = 64;
                cx.a0 = 1;
                cx.a1 = 150;
                cx.a2 = 7;
                let mut call = Effect::Idle;
                assert_eq!(batch.on_trap(&mut call, &mut cx, 8), trap::WRITE);
                assert_eq!((batch.next, batch.phase), (id + 1, RUNNING));
                assert_eq!(call, Effect::Write(150, 7));
                assert_eq!((cx.sepc, cx.a0), (0x80400000 + (i + 1) * 4, 7));
            }
            cx.a7 = 93;
            let (cause, action) = [
                (8, trap::EXIT),
                (7, trap::STORE),
                (15, trap::STORE),
                (2, trap::ILLEGAL),
            ][id as usize % 4];
            assert_eq!(batch.on_trap(&mut Effect::Idle, &mut cx, cause), action);
            assert_eq!((batch.next, batch.phase), (id + 1, WAITING));
        }
        assert!(!batch.dispatch(&mut launches));
        assert_eq!(launches.ids, (0..n).collect::<Vec<_>>());
        assert_eq!(launches.complete, Some(0x5555));
        assert_eq!((batch.next, batch.phase), (n, 2));
    }
}

#[test]
fn fatal_stops_the_batch() {
    for (cause, id, expected) in [
        (8, 64, trap::BAD_FD),
        (8, 124, trap::UNKNOWN_SYSCALL),
        (0x8000_0000_0000_0008, 64, trap::UNSUPPORTED),
    ] {
        let mut batch = kernel::batch::Batch::new(2);
        let mut launches = Launches::default();
        batch.dispatch(&mut launches);
        let mut cx = TrapContext::app_init_context(0x80400000, 0x90000000, 0);
        cx.a7 = id;
        assert_eq!(batch.on_trap(&mut Effect::Idle, &mut cx, cause), expected);
        assert_eq!((batch.next, batch.phase), (1, 3));
        assert_eq!(launches.ids, vec![0]);
        assert_eq!(launches.complete, None);
    }
}

const SIZE: usize = kernel::loader::APP_SIZE_LIMIT as usize;

struct Window {
    memory: Vec<u8>,
    source: Vec<u8>,
    cleared: usize,
    copied: usize,
    synced: bool,
}

impl hal::loader::Window for Window {
    fn clear_byte(&mut self, offset: u64) {
        assert_eq!(self.cleared, offset as usize);
        assert!(self.cleared < SIZE && self.copied == 0 && !self.synced);
        self.memory[1 + self.cleared] = 0;
        self.cleared += 1;
    }

    fn read_byte(&self, offset: u64) -> u8 {
        assert_eq!((self.cleared, self.copied), (SIZE, offset as usize));
        self.source[offset as usize]
    }

    fn write_byte(&mut self, offset: u64, value: u8) {
        assert_eq!(self.copied, offset as usize);
        assert!(!self.synced);
        self.memory[1 + self.copied] = value;
        self.copied += 1;
    }

    fn fence_i(&mut self) {
        assert_eq!(
            (self.cleared, self.copied, self.synced),
            (SIZE, self.source.len(), false)
        );
        self.synced = true;
    }
}

#[test]
fn replace_image() {
    let mut memory = vec![0xdd; SIZE + 2];
    for len in [SIZE, 1023, 1, 0] {
        let mut window = Window {
            memory,
            source: (0..len).map(|i| (i % 255 + 1) as u8).collect(),
            cleared: 0,
            copied: 0,
            synced: false,
        };
        let cx = kernel::batch::prepare(&mut window, len as u64, 0x90000000, 0x120);
        assert_eq!((cx.sepc, cx.sp, cx.sstatus), (0x80400000, 0x90000000, 0x20));
        assert!(window.synced);
        memory = window.memory;
        assert_eq!(&memory[1..1 + len], window.source.as_slice());
        assert!(memory[1 + len..1 + SIZE].iter().all(|&byte| byte == 0));
        assert_eq!((memory[0], memory[1 + SIZE]), (0xdd, 0xdd));
    }
}
