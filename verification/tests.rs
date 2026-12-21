//! Run the kernel's production control flow against an observable host device.
#[path = "../os/src/hal/mod.rs"]
mod hal;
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

    fn init_heap(&mut self) {
        self.events.push(Event::Heap);
    }
    fn init_trap(&mut self) {
        self.events.push(Event::InstallTrap);
    }

    fn image_count(&mut self) -> u64 {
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
            let total = boot::run(&mut port, start, end, ceiling);
            assert_eq!(total, 7);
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
            let expected = [Init(ceiling), Print(text), Heap, InstallTrap, ReadTable];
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

mod scheduler_tests;
mod syscall_tests;

#[test]
fn panic_after_boot() {
    let mut boot = Recorder::new(0, 5);
    kernel::boot::run(&mut boot, 0, 5, 0);
    let mut reporter = Recorder::new(0, 0);
    kernel::panic::fail(&mut reporter);
    assert_eq!(reporter.events, [Event::Panic, Event::Exit(0x5352_5354)]);
}

use hal::{
    loader::{Images, Window},
    timer::Clock,
};
use kernel::{context, dispatch, loader, task::Scheduler, timer, trap};

struct Slot<'a> {
    payload: &'a [u8],
    area: &'a mut [u8],
    cleared: u64,
    copied: u64,
}

impl Window for Slot<'_> {
    fn clear_byte(&mut self, offset: u64) {
        assert_eq!((offset, self.copied), (self.cleared, 0));
        self.area[offset as usize] = 0;
        self.cleared += 1;
    }
    fn read_byte(&self, offset: u64) -> u8 {
        assert_eq!(
            (self.cleared, self.copied),
            (loader::APP_SIZE_LIMIT, offset)
        );
        self.payload[offset as usize]
    }
    fn write_byte(&mut self, offset: u64, value: u8) {
        assert_eq!(offset, self.copied);
        self.area[offset as usize] = value;
        self.copied += 1;
    }
}

struct Resident {
    total: u64,
    count: u64,
    synced: bool,
    ram: Vec<u8>,
}

impl Images for Resident {
    fn install(&mut self, id: u64, base: u64) {
        assert!(!self.synced && id == self.count && id < self.total);
        assert_eq!(base, 0x8040_0000 + id * 0x20000);
        let offset = 1 + id as usize * 0x20000;
        let len = [1, 0x20000, 127, 0x1ffff][id as usize % 4];
        let payload: Vec<u8> = (0..len).map(|i| (id + i as u64 + 1) as u8).collect();
        let area = &mut self.ram[offset..offset + 0x20000];
        let mut slot = Slot {
            payload: &payload,
            area,
            cleared: 0,
            copied: 0,
        };
        loader::load(&mut slot, base, len as u64);
        assert_eq!((slot.cleared, slot.copied), (0x20000, len as u64));
        assert_eq!(&area[..len], &payload);
        assert!(area[len..].iter().all(|&b| b == 0));
        self.count += 1;
    }
    fn fence_i(&mut self) {
        assert!(!self.synced);
        assert_eq!(self.count, self.total);
        self.synced = true;
    }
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
        assert_eq!(at, self.now.saturating_add(100_000));
        self.requests.push(at);
    }
}

#[test]
fn resident_images() {
    for total in [1, 13, 16] {
        let mut port = Resident {
            total,
            count: 0,
            synced: false,
            ram: vec![0xa5; 0x200002],
        };
        let mut alarm = Alarm::default();
        let s = boot::start(&mut port, &mut alarm, total);
        assert_eq!((s.current, s.retired, s.total), (0, 0, total));
        assert!(port.synced);
        assert_eq!(port.ram[0], 0xa5);
        assert!(port.ram[1 + total as usize * 0x20000..]
            .iter()
            .all(|&b| b == 0xa5));
        assert_eq!(alarm.requests, [100_000]);
    }
}

#[test]
fn timer_deadlines() {
    assert_eq!(hal::timer::TICKS_PER_US, 10);
    for ticks in [0, 1, 123456, u64::MAX - 100_000, u64::MAX - 1, u64::MAX] {
        for period in [0, 1, 10, 100_000, u64::MAX] {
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
            [ticks.saturating_add(100_000), ticks.saturating_add(230_000)]
        );
    }
}

#[test]
fn initial_context() {
    use std::mem::{offset_of, size_of};
    assert_eq!(size_of::<trap::TrapContext>(), 272);
    assert_eq!(offset_of!(trap::TrapContext, sepc), 264);
    assert_eq!(size_of::<context::TaskContext>(), 112);
    for id in 0..16 {
        let (frame, saved) = context::initial(id, 0x80240000, 0x80250000, 0x122, 0x80200124);
        assert_eq!(frame.sepc, 0x80400000 + id * 0x20000);
        assert_eq!(frame.sp, 0x80240000 + 4096 * (id + 1));
        assert_eq!(frame.sstatus, 0x22);
        assert_eq!(
            (frame.x0_x1, frame.x3_x9, frame.a3_a6, frame.x18_x31),
            ([0; 2], [0; 7], [0; 4], [0; 14])
        );
        assert_eq!((frame.a0, frame.a1, frame.a2, frame.a7), (0, 0, 0, 0));
        assert_eq!(
            (saved.ra, saved.sp + 272, saved.s),
            (0x80200124, 0x80250000 + 8192 * (id + 1), [0; 12])
        );
    }
}

#[test]
fn dispatch_events() {
    let mut tasks = Scheduler::new(3);
    let mut alarm = Alarm::default();
    timer::init(&mut alarm);
    let mut ports = [(); 3].map(|_| syscall_tests::Port::new(0));
    let mut frames = [0, 1, 2].map(|id| context::initial(id, 0x80240000, 0x80250000, 0, 0).0);
    let tick = 0x8000000000000005;
    for (id, cause, call, action, next) in [
        (0, 8, 124, trap::YIELD, 1),
        (1, tick, 0, trap::TIMER, 2),
        (2, 2, 0, trap::ILLEGAL, 0),
        (0, 8, 169, trap::TIME, dispatch::KEEP),
        (0, 7, 0, trap::STORE, 1),
        (1, tick, 0, trap::TIMER, 1),
        (1, 8, 93, trap::EXIT, 16),
    ] {
        assert_eq!(tasks.current, id);
        let frame = &mut frames[id as usize];
        if call == 169 {
            assert_eq!(frame.a0, 0x55);
            trap::resume_yield(frame);
            assert_eq!(frame.a0, 0);
        }
        frame.a7 = call;
        frame.a0 = 0x55;
        let pc = frame.sepc;
        let port = &mut ports[id as usize];
        port.reset_event();
        alarm.now += 110_000;
        let alarms = alarm.requests.len();
        let result = dispatch::on_trap(&mut tasks, port, &mut alarm, frame, cause);
        assert_eq!(result, (action, next));
        assert_eq!(frame.sepc, pc + if cause == 8 { 4 } else { 0 });
        if action != trap::TIME {
            assert_eq!(frame.a0, 0x55);
        }
        assert_eq!(alarm.requests.len(), alarms + usize::from(cause == tick));
        assert_eq!(
            tasks.current,
            if next == dispatch::KEEP { id } else { next }
        );
    }
    assert_eq!(tasks.retired, 7);
}
