//! Run the kernel's production control flow against an observable host device.
#[path = "../os/src/hal/mod.rs"]
mod hal;
#[path = "../easy-fs/src/verified/mod.rs"]
mod verified;
#[macro_use]
#[path = "../os/src/kernel/mod.rs"]
mod kernel;

use core::fmt::Arguments;
use hal::{Layout, Platform};
use kernel::{boot, bss, logging};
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
    Heap,
    Activate,
    InstallTrap,
    ArmTimer,
    Mount,
    Initproc,
    SyncStacks,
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

    fn init_heap(&mut self) {
        self.events.push(Event::Heap);
    }
    fn activate_kernel(&mut self) {
        self.events.push(Event::Activate);
    }
    fn init_trap(&mut self) {
        self.events.push(Event::InstallTrap);
    }

    fn arm_timer(&mut self) {
        self.events.push(Event::ArmTimer);
    }
    fn mount(&mut self) {
        self.events.push(Event::Mount);
    }
    fn create_init(&mut self) {
        self.events.push(Event::Initproc);
    }
    fn sync_stacks(&mut self) {
        self.events.push(Event::SyncStacks);
    }

    fn report_panic(&mut self) {
        self.events.push(Event::Panic);
    }

    fn request_exit(&mut self, command: u32) {
        self.events.push(Event::Exit(command));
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
            let expected = [
                Init(ceiling),
                Print(text),
                Heap,
                Activate,
                InstallTrap,
                ArmTimer,
                Mount,
                Initproc,
                SyncStacks,
            ];
            assert_eq!(output, expected, "ceiling={ceiling}");
            port.assert_cleared();
        }
    }
}

#[test]
fn panic_before_logger_init() {
    let mut port = Recorder::new(0, 8);
    kernel::panic::fail(&mut port);
    assert_eq!(port.events, [Event::Panic, Event::Exit(0x5352_5354)]);
    assert_eq!(port.memory, [0xa5; 10]);
}

#[test]
fn panic_after_boot() {
    let mut boot = Recorder::new(0, 5);
    kernel::boot::run(&mut boot, 0, 5, 0);
    let mut reporter = Recorder::new(0, 0);
    kernel::panic::fail(&mut reporter);
    assert_eq!(reporter.events, [Event::Panic, Event::Exit(0x5352_5354)]);
}

#[derive(Default)]
struct Alarm {
    now: u64,
    enabled: bool,
    requests: Vec<u64>,
}
impl Clock for Alarm {
    fn enable(&mut self) {
        assert!(!self.enabled);
        self.enabled = true;
    }
    fn sample(&self) -> u64 {
        assert!(self.enabled);
        self.now
    }
    fn interval(&self) -> u64 {
        hal::timer::slice_ticks()
    }
    fn set(&mut self, at: u64) {
        assert!(self.enabled);
        assert_eq!(at, self.now.saturating_add(125_000));
        self.requests.push(at);
    }
}

#[test]
fn timer_deadlines() {
    assert_eq!(hal::timer::FREQUENCY, 12_500_000);
    for ticks in [0, 1, 123456, u64::MAX - 125_000, u64::MAX - 1, u64::MAX] {
        for period in [0, 1, 10, 125_000, u64::MAX] {
            assert_eq!(timer::deadline(ticks, period), ticks.saturating_add(period));
        }
        let mut alarm = Alarm {
            now: ticks,
            ..Default::default()
        };
        timer::init(&mut alarm);
        alarm.now = ticks.saturating_add(130_000);
        timer::program(&mut alarm);
        assert_eq!(
            alarm.requests,
            [ticks.saturating_add(125_000), ticks.saturating_add(255_000)]
        );
    }
}

use hal::timer::Clock;
use kernel::{mm::elf, timer};
mod frames_tests;
mod process_tests;
mod switch_tests;
mod walk_tests;

#[test]
fn segment_bounds_and_entry() {
    assert!(elf::accepts(0, 0, 0x2e74, 0x2e74, 0x1000, 0x4000));
    assert!(elf::accepts(0x3001, 0x4000, 0x4138, 0, 0x4000, 0x4000));
    assert!(!elf::accepts(0x3001, 0x3000, 1, 1, 0, 1));
    assert!(!elf::accepts(0, 1, 1, 1, 0, 1));
    assert!(!elf::accepts(0, 0, 1, 2, 0, 2));
    assert!(!elf::accepts(0, 0, 1, 1, u64::MAX, u64::MAX));
    assert!(!elf::accepts(0, 4096, u64::MAX, 0, 0, 0));
    assert!(!elf::accepts(0, 1 << 38, 1, 1, 0, 1));
    assert_eq!(elf::permissions(true, false, true), 0x1a);
    assert_eq!(elf::permissions(true, true, false), 0x16);
    assert!(elf::covers_entry(true, 0, 0x1000, 4095));
    assert!(!elf::covers_entry(true, 0, 0x1000, 4096));
    assert!(!elf::covers_entry(false, 0, 0x1000, 0));
    assert_eq!(elf::layout(0x8138), (0x9000, 0xa000, 0xc000));
    assert_eq!(elf::layout(0x9000), (0x9000, 0xa000, 0xc000));
}

#[test]
fn elf_tail_and_bss() {
    struct Page([u8; 4098], Vec<u8>);
    impl hal::elf::Page for Page {
        fn read(&self, index: u64) -> u8 {
            self.1[index as usize]
        }
        fn write(&mut self, index: u64, byte: u8) {
            self.0[index as usize + 1] = byte;
        }
    }
    for size in [0, 1, 257, 4095, 4096] {
        let data = (0..size).map(|i| (i * 13 + 1) as u8).collect();
        let mut page = Page([0xa5; 4098], data);
        elf::load(&mut page, size as u64);
        assert_eq!(&page.0[1..1 + size], page.1);
        assert!(page.0[1 + size..4097].iter().all(|&x| x == 0));
        assert_eq!((page.0[0], page.0[4097]), (0xa5, 0xa5));
    }
}

#[test]
fn pte_lifecycle() {
    use kernel::mm::pte;
    for ppn in [0, 1, 0x80201, (1 << 44) - 1] {
        assert_eq!(pte::token(ppn), (8 << 60) | ppn);
        for bits in 0..=255 {
            let mut word = 0;
            assert!(pte::publish(&mut word, ppn, bits));
            let old = (ppn << 10) | bits as u64 | 1;
            assert_eq!(word, old);
            assert!(!pte::publish(&mut word, 0, 2));
            assert_eq!(word, old);
            assert!(pte::revoke(&mut word));
            assert_eq!(word, 0);
            assert!(!pte::revoke(&mut word));
        }
    }
}

#[test]
fn syscall_routes() {
    use kernel::syscall::*;
    let calls = [
        (24, DUP),
        (35, UNLINK),
        (37, LINK),
        (56, OPEN),
        (57, CLOSE),
        (59, PIPE),
        (63, READ),
        (64, WRITE),
        (80, FSTAT),
        (93, EXIT),
        (101, SLEEP),
        (124, YIELD),
        (129, KILL),
        (140, SET_PRIORITY),
        (169, GET_TIME),
        (172, GETPID),
        (178, GETTID),
        (215, MUNMAP),
        (220, FORK),
        (221, EXEC),
        (222, MMAP),
        (260, WAITPID),
        (400, SPAWN),
        (460, THREAD_CREATE),
        (462, WAITTID),
        (463, MUTEX_CREATE),
        (464, MUTEX_LOCK),
        (466, MUTEX_UNLOCK),
        (467, SEMAPHORE_CREATE),
        (468, SEMAPHORE_UP),
        (469, ENABLE_DEADLOCK_DETECT),
        (470, SEMAPHORE_DOWN),
        (471, CONDVAR_CREATE),
        (472, CONDVAR_SIGNAL),
        (473, CONDVAR_WAIT),
    ];
    for i in 0..=500 {
        let expected = calls.iter().find(|(id, _)| *id == i).map_or(0, |c| c.1);
        assert_eq!(operation(i), expected);
    }
    assert_eq!(operation(u64::MAX), 0);
}

mod argv_tests;
mod deadlock_tests;
mod device_tests;
mod directory_tests;
mod files_tests;
mod pipe_tests;
mod storage_tests;
mod sync_tests;
mod thread_tests;

#[test]
fn fault_signals() {
    use kernel::{syscall::fault_number, trap};
    for (cause, signal) in [
        (1, 11),
        (2, 4),
        (5, 11),
        (7, 11),
        (12, 11),
        (13, 11),
        (15, 11),
        (8, 0),
        ((1 << 63) + 5, 0),
    ] {
        let mut cx = trap::TrapContext::initial(0xf6e, 0x1230, 0, 0, 0, 0);
        let action = trap::dispatch(&mut cx, cause);
        assert_eq!(fault_number(action), signal);
        assert_eq!(cx.sepc, if cause == 8 { 0xf72 } else { 0xf6e });
    }
}
