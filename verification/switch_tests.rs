//! Compare the shared choice and charge with the original dequeue rule.
use crate::hal::sched::Ready;
use crate::kernel::{
    context, task,
    trap::{self, TrapContext},
};
use core::mem::{offset_of, size_of};

#[derive(Clone, Debug, Default, PartialEq)]
struct Queue {
    // A stable identity, stride, and priority per entry.
    ready: Vec<(u64, u64, u64)>,
    removed: Option<(u64, u64, u64)>,
}

impl Ready for Queue {
    fn len(&self) -> u64 {
        self.ready.len() as u64
    }
    fn stride(&self, index: u64) -> u64 {
        self.ready[index as usize].1
    }
    fn priority(&self, index: u64) -> u64 {
        self.ready[index as usize].2
    }
    fn take(&mut self, index: u64, updated: u64) {
        let (id, _, prio) = self.ready.remove(index as usize);
        self.removed = Some((id, updated, prio));
    }
}

fn compare(mut q: Queue) {
    let mut reference = q.clone();
    let next = reference
        .ready
        .iter()
        .enumerate()
        .min_by_key(|(_, row)| row.1);
    let chosen = next.map(|(index, _)| index);
    if let Some(index) = chosen {
        let (id, score, prio) = reference.ready.remove(index);
        reference.removed = Some((id, score + 65536 / prio, prio));
    }
    assert_eq!(task::fetch(&mut q), chosen.is_some());
    assert_eq!(q, reference);
}

#[test]
fn scheduling() {
    compare(Queue::default());
    // Exhaust all score sequences of length <= 7 over three stride levels.
    for n in 1..=7 {
        for mut sample in 0..3u64.pow(n) {
            let mut q = Queue::default();
            for i in 0..n {
                let score = sample % 3;
                let prio = [2, 3, 16, 65536, 65537, i64::MAX as u64, 4][i as usize];
                q.ready.push((u64::from(i), score, prio));
                sample /= 3;
            }
            compare(q);
        }
    }
    // No bitmap limit. Force a minimum above index 64.
    compare(Queue {
        ready: (0..257).map(|i| (i, (256 - i) * 3, 17)).collect(),
        removed: None,
    });
}

#[test]
fn priority_limits() {
    for signed in [i64::MIN, -1, 0, 1, 2, 3, 65536, 65537, i64::MAX] {
        assert_eq!(task::valid_priority(signed as u64), signed >= 2);
    }
    assert_eq!(task::charge(17, 2), 32785);
    assert_eq!(task::charge(17, 3), 21862);
    assert_eq!(task::charge(17, 65536), 18);
    assert_eq!(task::charge(u64::MAX, 65537), u64::MAX);
}

#[test]
fn stack_and_trap_layout() {
    assert_eq!(size_of::<context::TaskContext>(), 14 * 8);
    assert_eq!(size_of::<TrapContext>(), 37 * 8);
    assert_eq!(offset_of!(TrapContext, kernel_satp), 34 * 8);
    assert_eq!(offset_of!(TrapContext, kernel_sp), 35 * 8);
    assert_eq!(offset_of!(TrapContext, trap_handler), 36 * 8);
    let mut high = 0xffff_ffff_ffff_f000;
    for id in 0..256 {
        let top = context::stack_top(id);
        assert_eq!(top, high);
        let ctx = context::initial(top, 0x8020_1234);
        assert_eq!(ctx.sp, high);
        assert_eq!(ctx.ra, 0x8020_1234);
        assert_eq!(ctx.s, [0; 12]);
        high = top - 65536 - 4096;
    }
}

#[test]
fn trap_events() {
    for (cause, action) in [
        (8, trap::ECALL),
        (5, trap::FAULT),
        (7, trap::FAULT),
        (13, trap::FAULT),
        (15, trap::FAULT),
        (2, trap::ILLEGAL),
        (0x8000_0000_0000_0005, trap::TIMER),
        (0x8000_0000_0000_0008, trap::UNSUPPORTED),
        (12, trap::FAULT),
        (1, trap::FAULT),
    ] {
        let top = context::stack_top(20);
        let token = 0x8000_0000_0008_2291;
        let mut f = TrapContext::initial(4094, 0xc000, 0x122, token, top, 0x8020_1234);
        f.a0 = 41;
        f.a7 = 124;
        assert_eq!(trap::dispatch(&mut f, cause), action);
        assert_eq!(f.sepc, if cause == 8 { 4098 } else { 4094 });
        assert_eq!((f.a0, f.a7, f.sstatus), (41, 124, 0x22));
        if cause == 8 {
            trap::return_value(&mut f, 0);
            assert_eq!(f.a0, 0);
        }
        assert_eq!(
            (f.kernel_satp, f.kernel_sp, f.trap_handler),
            (token, top, 0x8020_1234)
        );
        assert_eq!(f.sp, 0xc000);
    }
}

#[test]
fn checked_return() {
    struct View {
        trap: u64,
        user_bridge: u64,
        kernel_bridge: u64,
    }
    impl crate::hal::walk::PhysMem for View {
        fn read_pte(&self, page: u64, idx: u64) -> u64 {
            match (page, idx) {
                (1, 511) | (2, 511) | (4, 511) | (5, 511) => ((page + 1) << 10) | 1,
                (3, 510) => self.trap,
                (3, 511) => self.user_bridge,
                (6, 511) => self.kernel_bridge,
                _ => 0,
            }
        }
    }
    let user = (8 << 60) + 1;
    let kernel = (8 << 60) + 4;
    let mut view = View {
        trap: (7 << 10) | 7,
        user_bridge: (8 << 10) | 11,
        kernel_bridge: (8 << 10) | 11,
    };
    let valid = |mem: &View| trap::return_mappings(mem, user, kernel, 7, 8);
    assert!(valid(&view));
    view.trap |= 0xc0;
    view.kernel_bridge |= 0x40;
    assert!(valid(&view), "A/D bits are managed by hardware");
    assert!(!trap::return_mappings(&view, 1, kernel, 7, 8));
    assert!(!trap::return_mappings(&view, user, kernel, 8, 8));
    view.trap |= 16;
    assert!(!valid(&view), "private frame exposed to user");
    view.trap &= !16;
    view.user_bridge |= 4;
    assert!(!valid(&view), "writable trampoline");
    view.user_bridge &= !4;
    view.kernel_bridge += 1 << 10;
    assert!(!valid(&view), "different trampoline PPN");

    let top = context::stack_top(20);
    let mut frame = TrapContext::initial(0, 0xc000, 0, kernel, top, 0x8020_1234);
    assert!(trap::metadata(&frame, 20, kernel, 0x8020_1234));
    assert!(!trap::metadata(&frame, 21, kernel, 0x8020_1234));
    frame.trap_handler += 2;
    assert!(!trap::metadata(&frame, 20, kernel, 0x8020_1234));
}

#[test]
fn exec_requires_current_root_and_frame() {
    struct Images;
    impl crate::hal::walk::PhysMem for Images {
        fn read_pte(&self, page: u64, idx: u64) -> u64 {
            match (page, idx) {
                (1, 511) | (2, 511) | (4, 511) | (5, 511) | (7, 511) | (8, 511) => {
                    ((page + 1) << 10) | 1
                }
                (3, 510) => (100 << 10) | 7,
                (6, 510) => (101 << 10) | 7,
                (3, 511) | (6, 511) | (9, 511) => (102 << 10) | 11,
                _ => 0,
            }
        }
    }
    let mode = 8 << 60;
    let (old, new, kernel) = (mode + 1, mode + 4, mode + 7);
    assert!(trap::return_mappings(&Images, old, kernel, 100, 102));
    assert!(trap::return_mappings(&Images, new, kernel, 101, 102));
    assert!(!trap::return_mappings(&Images, old, kernel, 101, 102));
    assert!(!trap::return_mappings(&Images, new, kernel, 100, 102));
    let stack = 75;
    let top = context::stack_top(stack);
    let mut old_frame = TrapContext::initial(4, 0xd000, 0, kernel, top, 0x8020_1110);
    old_frame.a0 = 42;
    trap::dispatch(&mut old_frame, 8);
    let mut new_frame = TrapContext::initial(0, 0xc000, 0, kernel, top, 0x8020_1110);
    trap::return_value(&mut new_frame, 0);
    assert_eq!((old_frame.sepc, old_frame.a0), (8, 42));
    assert_eq!((new_frame.sepc, new_frame.a0), (0, 0));
    assert!(trap::metadata(&new_frame, stack, kernel, 0x8020_1110));
}

#[test]
fn link_arguments() {
    let mut frame = TrapContext::initial(0, 0xc000, 0, 0, 0, 0);
    frame.a7 = 37;
    frame.a0 = 0;
    frame.a1 = 0x9000;
    frame.a2 = 1;
    frame.a3 = 0xa000;
    frame.a4_a6 = [4, 5, 6];
    assert_eq!(trap::arguments(&frame), (0, 0x9000, 1, 0xa000));
}
