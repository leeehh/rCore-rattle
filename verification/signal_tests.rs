//! Execute the same per-process operations called by the RV64 trap path.
use crate::kernel::{
    signal::{fatal, first, valid_action, Signals},
    trap::{self, TrapContext},
};

fn frame() -> TrapContext {
    let mut cx = TrapContext::initial(0xf6e, 2, 0x122, 34, 35, 36);
    cx.x0_x1 = [0, 1];
    cx.x3_x9 = [3, 4, 5, 6, 7, 8, 9];
    cx.a0 = 10;
    cx.a1 = 11;
    cx.a2 = 12;
    cx.a3 = 13;
    cx.a4_a6 = [14, 15, 16];
    cx.a7 = 135;
    cx.x18_x31 = core::array::from_fn(|i| 18 + i as u64);
    cx
}

fn words(cx: &TrapContext) -> [u64; 37] {
    let mut w = [0; 37];
    w[0..2].copy_from_slice(&cx.x0_x1);
    w[2] = cx.sp;
    w[3..10].copy_from_slice(&cx.x3_x9);
    w[10..14].copy_from_slice(&[cx.a0, cx.a1, cx.a2, cx.a3]);
    w[14..17].copy_from_slice(&cx.a4_a6);
    w[17] = cx.a7;
    w[18..32].copy_from_slice(&cx.x18_x31);
    w[32..].copy_from_slice(&[
        cx.sstatus,
        cx.sepc,
        cx.kernel_satp,
        cx.kernel_sp,
        cx.trap_handler,
    ]);
    w
}

#[test]
fn action_table() {
    let mut s = Signals::new();
    for i in 0..32 {
        assert_eq!(s.action(i), (0, 40));
        assert_eq!(valid_action(i), !matches!(i, 9 | 19));
        if valid_action(i) {
            s.install(i, 4096 + i, 1 << i);
        }
    }
    for i in 0..32 {
        let expected = if matches!(i, 9 | 19) {
            (0, 40)
        } else {
            (4096 + i, 1 << i)
        };
        assert_eq!(s.action(i), expected);
    }
    for i in [32, 64, 524288, u64::MAX] {
        assert!(!valid_action(i));
        assert!(!s.send(i));
    }
    assert_eq!(s.pending, 0);
}

#[test]
fn lowest_pending() {
    let mut s = Signals::new();
    for i in (0..32).rev() {
        assert!(s.send(i));
        assert_eq!(s.pending, u32::MAX << i);
        assert!(!s.send(i));
        for j in 0..32 {
            let bits = (1 << i) | (1 << j);
            let expected = (0..32).find(|n| bits & (1 << n) != 0 && !matches!(n, 0 | 9 | 18 | 19));
            assert_eq!(first(bits), expected.unwrap_or(32));
        }
    }
    assert_eq!(first(0), 32);
    let mut bits = u32::MAX;
    for i in [2, 4, 6, 8, 9, 11] {
        assert_eq!(fatal(bits), i);
        bits &= !(1 << i);
    }
    assert_eq!(fatal(bits), 0);
}

#[test]
fn roundtrip() {
    let mut s = Signals::new();
    let mut cx = frame();
    s.install(10, 0x4b2, 0);
    assert_eq!(s.replace_mask(1 << 10), 0);
    assert!(s.send(10));
    assert!(!s.send(10));
    assert_eq!(s.poll(&mut cx), (false, 0));
    assert_eq!((s.pending, s.active), (1024, 32));

    assert_eq!(trap::dispatch(&mut cx, 8), trap::ECALL);
    trap::return_value(&mut cx, s.replace_mask(0) as u64);
    let mut expected = words(&cx);
    assert_eq!((expected[33], expected[10]), (0xf72, 1024));
    assert_eq!(s.poll(&mut cx), (false, 0));
    assert_eq!((s.pending, s.active), (0, 10));
    assert_eq!(words(&s.backup), expected);
    expected[33] = 0x4b2;
    expected[10] = 10;
    assert_eq!(words(&cx), expected);

    let mut handler = TrapContext::initial(0xa00, 0xb00, 0, 34, 35, 36);
    handler.a7 = 139;
    let value = s.restore(&mut handler);
    trap::return_value(&mut handler, value);
    assert_eq!(s.poll(&mut handler), (false, 0));
    expected[33] = 0xf72;
    expected[10] = 1024;
    assert_eq!(words(&handler), expected);
    assert_eq!(s.restore(&mut handler), u64::MAX);
    assert_eq!(words(&handler), expected);
}

#[test]
fn nonnested() {
    let mut s = Signals::new();
    let mut cx = frame();
    let original = words(&cx);
    s.install(10, 0x500, 1 << 19);
    s.install(12, 0x700, 0);
    assert!(s.send(12));
    assert!(s.send(10));
    assert_eq!(s.poll(&mut cx), (false, 0));
    assert_eq!(cx.sepc, 0x500);
    assert!(s.send(19));
    assert_eq!(s.poll(&mut cx), (false, 0));
    assert_eq!(s.active, 10);
    assert_eq!(s.pending, (1 << 19) | (1 << 12));
    assert_eq!(words(&s.backup), original);
    let value = s.restore(&mut cx);
    trap::return_value(&mut cx, value);
    assert_eq!(s.poll(&mut cx), (false, 0));
    assert_eq!((s.active, cx.sepc, cx.a0), (12, 0x700, 12));
    assert_eq!(words(&s.backup), original);
    assert_eq!(s.poll(&mut cx), (true, 0));
    assert!(s.send(18));
    assert_eq!(s.poll(&mut cx), (false, 0));
    assert_eq!(s.pending, 0);
}

#[test]
fn process_lifetime() {
    let mut s = Signals::new();
    let mut cx = frame();
    s.install(10, 0x500, 0);
    s.replace_mask(1 << 12);
    s.send(10);
    s.send(12);
    assert_eq!(s.poll(&mut cx), (false, 0));
    let mut child = s.fork();
    assert_eq!(child.action(10), (0x500, 0));
    assert_eq!(child.blocked, 1 << 12);
    assert_eq!(child.pending, 0);
    assert_eq!(child.restore(&mut cx), u64::MAX);
    s.exec();
    assert_eq!(s.action(10), (0, 40));
    assert_eq!(s.blocked, 1 << 12);
    assert_eq!(s.pending, 1 << 12);
    assert_eq!(s.restore(&mut cx), u64::MAX);
}

#[test]
fn stop_continue_and_faults() {
    let mut cx = frame();
    let mut s = Signals::new();
    s.replace_mask(1 << 19);
    assert!(s.send(19));
    assert_eq!(s.poll(&mut cx), (false, 0));
    assert_eq!(s.replace_mask(0), 1 << 19);
    assert_eq!(s.poll(&mut cx), (true, 0));
    assert!(s.send(18));
    assert_eq!(s.poll(&mut cx), (false, 0));
    assert!(s.send(19));
    assert_eq!(s.poll(&mut cx), (true, 0));
    assert!(s.send(9));
    assert_eq!(s.poll(&mut cx), (false, 9));
    for (cause, sig) in [(2, 4), (13, 11)] {
        let mut s = Signals::new();
        let before = words(&cx);
        trap::dispatch(&mut cx, cause);
        s.fault(sig);
        s.fault(sig);
        s.replace_mask(1 << sig);
        assert_eq!(s.poll(&mut cx), (false, sig));
        assert_eq!(words(&cx), before);
        s.replace_mask(0);
        s.install(sig, 0x600, 0);
        assert_eq!(s.poll(&mut cx), (false, 0));
        assert_eq!(cx.a0, sig);
        assert_eq!(s.pending, 0);
        assert_eq!(words(&s.backup), before);
    }
}
