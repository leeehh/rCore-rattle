//! Private QEMU regression. A semaphore and the lock establish ordering.
#![no_std]
#![no_main]

use core::sync::atomic::{AtomicUsize, Ordering};
use user_lib::{
    condvar_create, exit, gettid, mutex_blocking_create, mutex_create, mutex_lock, println,
    semaphore_create, semaphore_down, sys_condvar_signal, sys_condvar_wait,
    sys_enable_deadlock_detect, sys_mutex_unlock, sys_semaphore_up, sys_waittid, thread_create,
    waittid, yield_,
};

const LOCK: usize = 0;
const SPIN: usize = 1;
const READY: usize = 0;
const EMPTY: usize = 1;
const CV: usize = 0;
const DENIED: isize = -0xDEAD;
static PHASE: AtomicUsize = AtomicUsize::new(0);

fn check_admission() {
    assert_eq!(sys_enable_deadlock_detect(1), 0);
    assert_eq!(sys_enable_deadlock_detect(2), -1);
    // The bad switch value must leave detection enabled. Every rejection
    // must clear the test request before the subsequent snapshot check.
    for id in [LOCK, SPIN] {
        assert_eq!(mutex_lock(id), 0);
        assert_eq!(mutex_lock(id), DENIED);
        assert_eq!(sys_enable_deadlock_detect(1), 0);
        assert_eq!(sys_mutex_unlock(id), 0);
        assert_eq!(mutex_lock(id), 0);
        assert_eq!(sys_mutex_unlock(id), 0);
    }
    assert_eq!(semaphore_down(READY), DENIED);
    assert_eq!(sys_enable_deadlock_detect(1), 0);
    assert_eq!(sys_semaphore_up(READY), 0);
    assert_eq!(semaphore_down(READY), 0);
    assert_eq!(semaphore_down(READY), DENIED);
    assert_eq!(sys_enable_deadlock_detect(1), 0);
    assert_eq!(sys_enable_deadlock_detect(0), 0);
}

fn worker(arg: usize) -> ! {
    assert_eq!(arg, 0x1234);
    assert!(gettid() > 0);
    assert_eq!(sys_semaphore_up(READY), 0);
    // Main owns LOCK until its wait releases it and registers on CV.
    assert_eq!(mutex_lock(LOCK), 0);
    PHASE.store(1, Ordering::SeqCst);
    assert_eq!(sys_condvar_signal(CV), 0);
    yield_();
    PHASE.store(2, Ordering::SeqCst);
    assert_eq!(sys_mutex_unlock(LOCK), 0);
    exit(37)
}

fn take_zero() -> ! {
    PHASE.store(3, Ordering::Release);
    assert_eq!(semaphore_down(EMPTY), 0);
    exit(77)
}

#[no_mangle]
fn main() -> i32 {
    assert_eq!(gettid(), 0);
    assert_eq!(mutex_blocking_create(), LOCK as isize);
    assert_eq!(mutex_create(), SPIN as isize);
    assert_eq!(semaphore_create(0), READY as isize);
    assert_eq!(condvar_create(), CV as isize);
    check_admission();

    assert_eq!(mutex_lock(LOCK), 0);
    assert_eq!(sys_condvar_signal(CV), 0); // No stored notification.
    let tid = thread_create(worker as *const () as usize, 0x1234);
    assert!(tid > 0);
    assert_eq!(semaphore_down(READY), 0);
    assert_eq!(sys_waittid(tid as usize), -2);
    assert_eq!(PHASE.load(Ordering::SeqCst), 0);
    assert_eq!(sys_condvar_wait(CV, LOCK), 0);
    assert_eq!(PHASE.load(Ordering::SeqCst), 2);
    assert_eq!(sys_mutex_unlock(LOCK), 0);
    assert_eq!(waittid(tid as usize), 37);
    assert_eq!(sys_waittid(tid as usize), -1);
    assert_eq!(sys_enable_deadlock_detect(1), 0);
    assert_eq!(sys_enable_deadlock_detect(0), 0);
    // READY already has units charged to main. Use a fresh resource
    // with no holders, so no possible completion can satisfy this request.
    assert_eq!(semaphore_create(0), EMPTY as isize);
    let waiter = thread_create(take_zero as *const () as usize, 0);
    assert!(waiter > 0);
    // Wait for the disabled detector to record the blocked request.
    // No other thread can produce a permit until this test calls up.
    while PHASE.load(Ordering::Acquire) != 3 {
        yield_();
    }
    user_lib::sleep_blocking(30);
    let enabled = sys_enable_deadlock_detect(1);
    assert_eq!(enabled, -1);
    assert_eq!(sys_semaphore_up(EMPTY), 0);
    assert_eq!(waittid(waiter as usize), 77);
    assert_eq!(sys_enable_deadlock_detect(1), 0);
    assert_eq!(semaphore_down(EMPTY), DENIED);
    println!("RV64 synchronization and detection OK");
    0
}
