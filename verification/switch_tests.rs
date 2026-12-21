//! Compare the shared scheduler to the reference Vec scan. Exercise the
//! original 16/17 boundary and the last bit in the retirement bitmap.
use crate::kernel::{
    context,
    task::{Scheduler, DONE},
    trap::{self, TrapContext},
};
use core::mem::{offset_of, size_of};

fn compare(total: u64, current: u64, retired: u64) {
    let retired = retired & !(1 << current);
    for retire in [false, true] {
        let mut state = Scheduler {
            total,
            current,
            retired,
        };
        let expected = if retire {
            retired | (1 << current)
        } else {
            retired
        };
        let first = (current + 1..=current + total)
            .map(|id| id % total)
            .find(|id| expected & (1 << id) == 0)
            .unwrap_or(DONE);
        let selected = state.schedule(retire);
        assert_eq!(
            (selected, state.current, state.retired, state.total),
            (first, first, expected, total)
        );
    }
}

#[test]
fn scheduling() {
    for total in 1..=64 {
        for current in 0..total {
            if total <= 12 {
                for retired in 0..(1 << total) {
                    compare(total, current, retired);
                }
            } else {
                for mask in [0, u64::MAX, 0x5555_5555_5555_5555, 0xaaaa_aaaa_aaaa_aaaa] {
                    compare(total, current, mask);
                }
                for other in 0..total {
                    compare(total, current, !(1 << other));
                }
            }
        }
        let mut state = Scheduler::new(total);
        for id in 0..total {
            assert_eq!(state.current, id);
            state.schedule(true);
        }
        assert_eq!(state.current, DONE);
    }
}

#[test]
fn stack_and_trap_layout() {
    assert_eq!(size_of::<context::TaskContext>(), 14 * 8);
    assert_eq!(size_of::<TrapContext>(), 37 * 8);
    assert_eq!(offset_of!(TrapContext, kernel_satp), 34 * 8);
    assert_eq!(offset_of!(TrapContext, kernel_sp), 35 * 8);
    assert_eq!(offset_of!(TrapContext, trap_handler), 36 * 8);
    let mut high = 0xffff_ffff_ffff_f000;
    for id in 0..64 {
        let top = context::stack_top(id);
        assert_eq!(top, high);
        let ctx = context::initial(top, 0x8020_1234);
        assert_eq!(ctx.sp, high);
        assert_eq!(ctx.ra, 0x8020_1234);
        assert_eq!(ctx.s, [0; 12]);
        high = top - 8192 - 4096;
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
        (12, trap::UNSUPPORTED),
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
