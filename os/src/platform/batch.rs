//! The linker image table, live single-hart state and assembly handoff.

use super::{loader::Window, qemu, sync::UPSafeCell};
use crate::hal::batch::Launcher;
use crate::kernel::{
    batch::{prepare, Batch},
    loader::{APP_BASE, APP_SIZE_LIMIT},
    trap::TrapContext,
};
use lazy_static::lazy_static;
use riscv::register::sstatus;

unsafe extern "C" {
    static _num_app: [u64; 18];
    static user_stack_top: u8;
    static mut first_trap_frame: TrapContext;
    fn __restore(cx: *mut TrapContext) -> !;
}

lazy_static! {
    // SAFETY: build.rs emits n, n+1 aligned boundaries and padding to 18 words.
    // The linker places all images and the table below the application window.
    static ref IMAGES: &'static [u64] = unsafe {
        let count = _num_app[0] as usize;
        assert!(count <= 16);
        &_num_app[1..count + 2]
    };
    // SAFETY: one hart, no nested interrupts. Release before every sret.
    pub(super) static ref CURRENT: UPSafeCell<Option<Batch>> = unsafe { UPSafeCell::new(None) };
}

pub(super) fn init() -> u64 {
    let n = IMAGES.len() - 1;
    println!("[kernel] num_app = {}", n);
    for (id, pair) in IMAGES.windows(2).enumerate() {
        assert!(pair[0] < pair[1] && pair[1] <= APP_BASE && pair[1] - pair[0] <= APP_SIZE_LIMIT);
        println!("[kernel] app_{} [{:#x}, {:#x})", id, pair[0], pair[1]);
    }
    n as u64
}

struct Slot {
    frame: Option<TrapContext>,
}

impl Launcher for Slot {
    fn install(&mut self, id: u64) {
        println!("[kernel] Loading app_{}", id);
        let start = IMAGES[id as usize];
        let len = IMAGES[id as usize + 1] - start;
        // SAFETY: init checked this linker interval. The old app has stopped.
        let mut window = unsafe { Window::new(start, len) };
        let sp = &raw const user_stack_top as u64;
        self.frame = Some(prepare(&mut window, len, sp, sstatus::read().bits() as u64));
    }

    fn complete(&mut self, word: u32) {
        println!("All applications completed!");
        qemu::exit(word)
    }
}

pub(super) fn next_frame() -> TrapContext {
    let mut slot = Slot { frame: None };
    let mut current = CURRENT.exclusive_access();
    let batch = current.as_mut().unwrap();
    assert!(batch.dispatch(&mut slot));
    slot.frame.unwrap()
}

pub(crate) fn start(batch: Batch) -> ! {
    *CURRENT.exclusive_access() = Some(batch);
    let frame = next_frame();
    // SAFETY: the kernel stack is unused until the first restore. Subsequent
    // traps recreate the frame in exactly this slot on the same hart.
    unsafe {
        let cx = &raw mut first_trap_frame;
        cx.write(frame);
        __restore(cx)
    }
}
