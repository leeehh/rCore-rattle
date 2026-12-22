//! Additional shell commands packaged only into disposable images.
#![no_std]
#![no_main]
use core::sync::atomic::{AtomicBool, Ordering};
use user_lib::{
    exit, fork, get_time, gettid, println, semaphore_create, semaphore_down, sleep_blocking,
    sys_waittid, thread_create, waitpid, waittid, yield_,
};

static ENTERED: AtomicBool = AtomicBool::new(false);

fn child(code: usize) -> ! {
    assert_eq!(gettid(), 1);
    ENTERED.store(true, Ordering::Release);
    match code {
        0 => {
            sleep_blocking(160);
            println!("unexpected stale wake");
            exit(90)
        }
        1 => {
            semaphore_down(0);
            exit(91)
        }
        _ => exit(code as i32),
    }
}

fn launch(arg: usize) {
    ENTERED.store(false, Ordering::Relaxed);
    assert_eq!(thread_create(child as *const () as usize, arg), 1);
    while !ENTERED.load(Ordering::Acquire) {
        yield_();
    }
    sleep_blocking(20);
}

#[no_mangle]
fn main(argc: usize, _: &[&str]) -> i32 {
    let blocked = argc == 2;
    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 {
        if blocked {
            assert_eq!(semaphore_create(0), 0);
        }
        launch(blocked as usize);
        assert_eq!(sys_waittid(1), -2);
        return 37;
    }
    let mut status = 0;
    assert_eq!(waitpid(pid as usize, &mut status), pid);
    assert_eq!(status, 37);
    if blocked {
        println!("RV64 blocked process reaped");
        return 0;
    }
    let start = get_time();
    sleep_blocking(190);
    assert!(get_time() - start >= 189);
    assert_eq!(sys_waittid(0), -1);
    // The reference returns the TID to the allocator at exit, before join.
    launch(11);
    launch(22);
    assert_eq!(waittid(1), 22);
    assert_eq!(sys_waittid(1), -1);
    println!("RV64 thread slots, sleep and cancellation OK");
    0
}
