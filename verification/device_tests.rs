use crate::hal::{Platform, gpu::Display, interrupt::Controller};
use crate::kernel::{
    boot,
    fs::{fd, pipe},
    gpu, input, interrupt, task,
};

#[derive(Default)]
struct Board {
    memory: [u8; 8],
    phases: Vec<&'static str>,
}

macro_rules! steps {
    ($($name:ident),*) => {
        $(fn $name(&mut self) { self.phases.push(stringify!($name)); })*
    };
}

impl Platform for Board {
    fn write(&mut self, address: u64, value: u8) {
        assert!(self.phases.is_empty());
        self.memory[address as usize] = value;
    }
    steps!(
        read_dtb,
        activate_memory,
        init_uart,
        init_log,
        init_gpu,
        init_keyboard,
        init_mouse,
        init_trap,
        enable_timer,
        arm_timer,
        init_plic,
        mount,
        create_init,
        enable_async
    );
}

#[test]
fn startup() {
    for (start, end) in [(1, 7), (4, 4), (0, 8)] {
        let mut board = Board {
            memory: [0xa5; 8],
            ..Board::default()
        };
        boot::run(&mut board, start, end);
        for (i, v) in board.memory.iter().enumerate() {
            assert_eq!(
                *v,
                if (start..end).contains(&(i as u64)) {
                    0
                } else {
                    0xa5
                }
            );
        }
        assert_eq!(
            board.phases,
            [
                "read_dtb",
                "activate_memory",
                "init_uart",
                "init_log",
                "init_gpu",
                "init_keyboard",
                "init_mouse",
                "init_trap",
                "enable_timer",
                "arm_timer",
                "init_plic",
                "mount",
                "create_init",
                "enable_async"
            ]
        );
    }
}

struct Plic(u32, Vec<u32>);
impl Controller for Plic {
    fn claim(&mut self) -> u32 {
        self.1.push(0);
        self.0
    }
    fn dispatch(&mut self, device: u8) {
        self.1.push(device as u32);
    }
    fn complete(&mut self, id: u32) {
        self.1.push(id);
    }
}

#[test]
fn irq() {
    for id in 0..=96 {
        let mut p = Plic(id, vec![]);
        let device = match id {
            5 => 1,
            6 => 2,
            8 => 3,
            10 => 4,
            _ => 0,
        };
        assert_eq!(interrupt::service(&mut p), (device != 0, id));
        assert_eq!(
            p.1,
            if device == 0 {
                vec![0]
            } else {
                vec![0, device, id]
            }
        );
        let r = interrupt::registers(id as u64);
        assert_eq!(r.0, (1..=95).contains(&id));
        if r.0 {
            assert_eq!(
                (r.1, r.2, r.3),
                (
                    (4 * id) as u64,
                    (0x2080 + 4 * (id / 32)) as u64,
                    (id % 32) as u64
                )
            );
        }
    }
    assert_eq!(interrupt::mmio(interrupt::KEYBOARD_IRQ), 0x10006000);
    assert_eq!(interrupt::mmio(interrupt::MOUSE_IRQ), 0x10005000);
}

#[test]
fn events() {
    for (keys, motion, source) in [
        (false, false, 0),
        (true, true, 1),
        (false, true, 2),
        (true, false, 1),
    ] {
        assert_eq!(input::select(keys, motion), source);
        assert_eq!(input::key_pressed(!keys), keys as u8);
    }
    assert_eq!(input::encode(2, 1, (-4i32) as u32), 0x0002_0001_ffff_fffc);
    assert_eq!(input::encode(u16::MAX, u16::MAX, u32::MAX), u64::MAX);
    assert_eq!(input::encode(0, 0, 0), 0);
    for n in 0..=16 {
        assert_eq!(input::notify(n), n != 0);
    }
}

struct Gpu(u64, u64, bool, bool);
impl Display for Gpu {
    fn framebuffer(&self) -> (u64, u64) {
        (self.0, self.1)
    }
    fn map(&mut self, start: u64, end: u64, delta: u64, perm: u8) {
        assert!(!self.2);
        assert_eq!(start, 0x1000_0000);
        assert_eq!(end - start, self.1);
        assert_eq!(start + delta * 4096, self.0);
        assert_eq!(perm, 0x16);
        self.2 = true;
    }
    fn flush(&mut self) {
        self.3 = true;
    }
}

#[test]
fn display() {
    for (base, len, ok) in [
        (0x8020_0000, 1280 * 800 * 4, true),
        (0x87fff000, 4096, true),
        (0x80200001, 4096, false),
        (0x80200000, 0, false),
        (0x87fff000, 8192, false),
        (0x80200000, 4095, false),
        (u64::MAX, 4096, false),
    ] {
        let mut p = Gpu(base, len, false, false);
        assert_eq!(gpu::framebuffer(&mut p), if ok { 0x10000000 } else { 0 });
        assert_eq!(p.2, ok);
        assert_eq!(gpu::flush(&mut p), 0);
        assert!(p.3);
    }
    assert!(!gpu::copy_page(17, 17));
    assert!(gpu::copy_page(17, 20));
}

#[test]
fn lifetime() {
    assert_eq!(task::stack(4096, 2), (true, 4096 + 24576));
    assert_eq!(
        task::stack(0x4000000000 - 8192, 0),
        (true, 0x4000000000 - 8192)
    );
    assert_eq!(task::stack(u64::MAX, 1), (false, 0));
    assert_eq!(task::trap_va(0) - task::trap_va(1), 4096);
    for code in [0, 1, u32::MAX - 1, u32::MAX] {
        assert_eq!(task::wait(0, 1, true, true, code), (true, code));
        assert_eq!(task::wait(0, 1, true, false, code), (false, u32::MAX - 1));
        assert_eq!(task::wait(0, 0, true, true, code), (false, u32::MAX));
        assert_eq!(task::wait(0, 1, false, true, code), (false, u32::MAX));
    }
}

impl crate::hal::fs::Cells for [u8; 32] {
    fn set(&mut self, i: u64, b: u8) {
        self[i as usize] = b;
    }
    fn get(&self, i: u64) -> u8 {
        self[i as usize]
    }
}
impl crate::hal::fs::Table for [bool; 4] {
    fn len(&self) -> u64 {
        4
    }
    fn occupied(&self, i: u64) -> bool {
        self[i as usize]
    }
}

#[test]
fn pipes() {
    assert_eq!(fd::first(&[true, false, true, false]), 1);
    assert_eq!(fd::first(&[true; 4]), 4);
    let mut ring = pipe::empty();
    let mut cells = [0; 32];
    for n in 0..6 {
        for b in 0..32 {
            assert_eq!(pipe::choice(true, ring.used, true, 1), pipe::MOVE);
            pipe::push(&mut ring, &mut cells, 32 * n + b);
        }
        assert_eq!(pipe::choice(true, ring.used, true, 1), pipe::WAIT);
        for b in 0..32 {
            assert_eq!(pipe::pop(&mut ring, &cells), 32 * n + b);
        }
        assert_eq!(pipe::choice(false, ring.used, true, 1), pipe::WAIT);
        assert_eq!(pipe::choice(false, ring.used, false, 1), pipe::DONE);
    }
}

impl crate::hal::interrupt::Setup for Plic {
    fn thresholds(&mut self, supervisor: u32, machine: u32) {
        assert_eq!((supervisor, machine), (0, 1));
        self.1.push(0);
    }
    fn arm(&mut self, id: u32, priority: u32) {
        assert_eq!(priority, 1);
        self.1.push(id);
    }
    fn unmask(&mut self) {
        self.1.push(11);
    }
}

#[test]
fn configure() {
    let mut p = Plic(0, vec![]);
    interrupt::configure(&mut p);
    assert_eq!(p.1, [0, 5, 6, 8, 10, 11]);
}
