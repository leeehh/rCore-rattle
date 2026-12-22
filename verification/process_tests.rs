//! Exercise the exact decision procedures called by the RV64 adapters.
use crate::hal::process::{Children, Departure, Exec, Publication, Reap};
use crate::kernel::{process, trap::TrapContext};

struct Family(Vec<(u64, bool)>);

impl Children for Family {
    fn child(&self, index: u64) -> (u64, bool) {
        self.0[index as usize]
    }
}

#[test]
fn first_waitable() {
    // Compare every live/zombie arrangement and every matching filter with
    // an independent search of a sparse, non-PID-ordered child list.
    for n in 0..=7 {
        for mask in 0..(1 << n) {
            let family = Family((0..n).map(|i| (19 - i * 2, mask & (1 << i) != 0)).collect());
            for target in (0..22).chain([u64::MAX]) {
                let matches = |p: u64| target == u64::MAX || target == p;
                let first = family.0.iter().position(|&(p, z)| matches(p) && z);
                let (status, index) = process::wait(&family, n, target);
                if let Some(expected) = first {
                    assert_eq!((status, index), (2, expected as u64));
                } else if family.0.iter().any(|&(p, _)| matches(p)) {
                    assert_eq!(status, 1);
                    let (p, z) = family.0[index as usize];
                    assert!(matches(p) && !z);
                } else {
                    assert_eq!(status, 0);
                }
            }
        }
    }
}

struct Collector {
    index: u64,
    allowed: bool,
    result: Option<u32>,
    removed: bool,
}

impl Reap for Collector {
    fn write(&mut self, code: u32) -> bool {
        assert!(!self.removed && self.result.is_none());
        if self.allowed {
            self.result = Some(code);
        }
        self.allowed
    }

    fn remove(&mut self, index: u64) {
        assert!(self.result.is_some() && !self.removed);
        assert_eq!(index, self.index);
        self.removed = true;
    }
}

#[test]
fn copyout_before_reap() {
    let mut slot = Collector {
        index: 9,
        allowed: false,
        result: None,
        removed: false,
    };
    let code = (-233i32) as u32;
    assert!(!process::collect(&mut slot, 9, code));
    assert!(!slot.removed && slot.result.is_none());
    slot.allowed = true;
    assert!(process::collect(&mut slot, 9, code));
    assert!(slot.removed);
    assert_eq!(slot.result, Some(code));
}

#[derive(Default)]
struct Child {
    linked: bool,
    queued: bool,
}

impl Publication for Child {
    fn link(&mut self) {
        assert!(!self.linked && !self.queued);
        self.linked = true;
    }

    fn enqueue(&mut self) {
        assert!(self.linked && !self.queued);
        self.queued = true;
    }
}

#[test]
fn child_return() {
    let mut frame = TrapContext::initial(0x1234, 0xc000, 0x110, 13, 0x20000, 42);
    frame.a0 = 47;
    frame.a2 = 33;
    frame.a7 = 220;
    process::fork_frame(&mut frame, 0x10000);
    assert_eq!(
        (frame.sepc, frame.sp, frame.sstatus),
        (0x1234, 0xc000, 0x10)
    );
    assert_eq!((frame.a0, frame.a2, frame.a7), (0, 33, 220));
    assert_eq!(
        (frame.kernel_satp, frame.kernel_sp, frame.trap_handler),
        (13, 0x10000, 42)
    );
    let mut child = Child::default();
    process::publish(&mut child);
    assert!(child.linked && child.queued);
    assert_eq!(process::defaults(), (0, 16));
}

#[derive(Default, Debug, PartialEq)]
struct Orphans {
    code: Option<u32>,
    adopted: Vec<u64>,
    detached: bool,
    recycled: bool,
}

impl Departure for Orphans {
    fn zombie(&mut self, code: u32) {
        assert_eq!(*self, Self::default());
        self.code = Some(code);
    }
    fn adopt(&mut self, index: u64) {
        assert!(self.code.is_some() && !self.detached);
        self.adopted.push(index);
    }
    fn detach(&mut self) {
        assert!(self.code.is_some() && !self.detached);
        self.detached = true;
    }
    fn recycle(&mut self) {
        assert!(self.detached && !self.recycled);
        self.recycled = true;
    }
}

#[test]
fn adopt_in_order() {
    let mut init = Orphans::default();
    assert!(!process::exit(&mut init, 0, 2, 33));
    assert_eq!(init, Orphans::default());
    for count in [0, 1, 17, 64, 800] {
        let mut task = Orphans::default();
        assert!(process::exit(&mut task, 4, count, 0xffff_fffe));
        assert_eq!(task.code, Some(0xffff_fffe));
        assert!(task.detached && task.recycled);
        assert_eq!(task.adopted, (0..count).collect::<Vec<_>>());
    }
}

#[test]
fn allocator() {
    assert_eq!(process::allocate(0, u64::MAX), (0, 1));
    assert_eq!(process::allocate(9, u64::MAX), (9, 10));
    assert_eq!(process::allocate(9, 6), (6, 9));
    assert!(process::releasable(9, 6, false));
    assert!(!process::releasable(9, 6, true));
    assert!(!process::releasable(9, 9, false));
    assert!(!process::releasable(9, 10, false));
}

struct Image {
    frame: Option<TrapContext>,
    heap: (u64, u64, u64),
    installed: bool,
    retired: bool,
}
impl Exec for Image {
    fn seed(&mut self, frame: TrapContext) {
        assert!(self.frame.is_none() && !self.installed);
        self.frame = Some(frame);
    }
    fn commit(&mut self, base: u64, bottom: u64, brk: u64) {
        assert!(self.frame.is_some() && !self.installed && !self.retired);
        self.heap = (base, bottom, brk);
        self.installed = true;
    }
    fn retire(&mut self) {
        assert!(self.installed && !self.retired);
        self.retired = true;
    }
}

#[test]
fn replace_image() {
    for sp in [0xc000, 0x12000] {
        let mut image = Image {
            frame: None,
            heap: (0xc000, 0xc000, 0xd000),
            installed: false,
            retired: false,
        };
        let ret = process::exec(
            &mut image,
            0x4000,
            sp,
            sp - 40,
            2,
            sp - 24,
            0x123,
            314,
            0x20000,
            384,
        );
        assert_eq!(ret, 2);
        assert!(image.installed && image.retired);
        let frame = image.frame.unwrap();
        assert_eq!(
            (frame.sepc, frame.sp, frame.a0, frame.a1, frame.sstatus),
            (0x4000, sp - 40, 2, sp - 24, 0x23)
        );
        assert_eq!(
            (frame.kernel_satp, frame.kernel_sp, frame.trap_handler),
            (314, 0x20000, 384)
        );
        assert_eq!(image.heap, (sp, sp, sp));
    }
}
