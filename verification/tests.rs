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
            boot::run(&mut port, start, end, ceiling);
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
            let expected = [Init(ceiling), Print(text), Exit(0x5555)];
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
