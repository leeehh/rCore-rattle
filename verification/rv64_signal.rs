//! Signal lifecycle and Trap frame regression on an actual RV64 user stack.
#![no_std]
#![no_main]

use core::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use user_lib::{
    close, exec, fork, getpid, kill, mmap, munmap, pipe, println, read, sigaction, sigprocmask,
    sigreturn, syscall, waitpid, SignalAction, SIGILL, SIGSTOP, SIGUSR1, SIGUSR2,
    SYSCALL_SIGACTION,
};

static SEEN: AtomicUsize = AtomicUsize::new(0);

extern "C" fn received(sig: usize) {
    assert_eq!(sig, SIGUSR1 as usize);
    SEEN.store(sig, SeqCst);
    sigreturn();
    panic!("returned to the handler");
}

extern "C" fn deferred(sig: usize) {
    assert_eq!(sig, SIGUSR2 as usize);
    assert_eq!(SEEN.swap(21, SeqCst), 20);
    sigreturn();
    panic!("returned to the second handler");
}

extern "C" fn outer(sig: usize) {
    assert_eq!(sig, SIGUSR1 as usize);
    assert_eq!(kill(getpid() as usize, SIGUSR2), 0);
    assert_eq!(SEEN.swap(20, SeqCst), SIGUSR1 as usize);
    sigreturn();
    panic!("returned to the first handler");
}

// Replace the image inside a handler, with a live saved frame.
extern "C" fn replace_image(_: usize) {
    let args = [b"new-image\0".as_ptr(), core::ptr::null()];
    exec("rv64_signal\0", &args);
    panic!("exec failed");
}

fn set(number: i32, handler: extern "C" fn(usize)) -> SignalAction {
    let mut old = SignalAction::default();
    let mut new = SignalAction::default();
    new.handler = handler as *const () as usize;
    assert_eq!(sigaction(number, Some(&new), Some(&mut old)), 0);
    old
}

// Failed copy-out leaves both the action and user memory untouched. A
// successful request may use the same unaligned address for both records.
fn records() {
    let base = 0x4000_0000usize;
    let dst = base + 4091;
    assert_eq!(mmap(base, 4096, 3), 0);
    let input = [received as *const () as usize, 7];
    unsafe { core::ptr::write_bytes(dst as *mut u8, 0x5a, 5) };
    let sig = SIGUSR2 as usize;
    assert_eq!(
        syscall(SYSCALL_SIGACTION, [sig, input.as_ptr() as usize, dst]),
        -1
    );
    for i in dst..base + 4096 {
        assert_eq!(unsafe { (i as *const u8).read_volatile() }, 0x5a);
    }
    assert_eq!(mmap(base + 4096, 4096, 3), 0);
    let record = dst as *mut [usize; 2];
    unsafe { record.write_unaligned(input) };
    assert_eq!(syscall(SYSCALL_SIGACTION, [sig, dst, dst]), 0);
    assert_eq!(unsafe { record.read_unaligned() }, [0, 40]);
    let old = set(SIGUSR2, deferred);
    assert_eq!(old.handler, input[0]);
    assert_eq!(old.mask.bits(), 7);
    assert_eq!(munmap(base, 4096), 0);
    assert_eq!(munmap(base + 4096, 4096), 0);
}

fn wait(child: isize, expected: i32) {
    let mut code = 0;
    assert_eq!(waitpid(child as usize, &mut code), child);
    assert_eq!(code, expected);
    assert_eq!(kill(child as usize, SIGUSR1), -1);
}

#[no_mangle]
fn main(argc: usize, argv: &[&str]) -> i32 {
    if argc == 1 && argv[0] == "new-image" {
        assert_eq!(sigreturn(), -1);
        assert_eq!(set(SIGUSR1, received).handler, 0);
        return 0;
    }
    let me = getpid() as usize;
    assert_eq!(set(SIGUSR1, received).handler, 0);
    let bit = 1u32 << SIGUSR1;
    assert_eq!(sigprocmask(bit), 0);
    assert_eq!(kill(me, SIGUSR1), 0);
    assert_eq!(kill(me, SIGUSR1), -1);
    assert_eq!(SEEN.load(SeqCst), 0);
    assert_eq!(sigprocmask(0), bit as isize);
    assert_eq!(SEEN.load(SeqCst), SIGUSR1 as usize);
    assert_eq!(sigreturn(), -1);
    for bad in [-1, 32, 1 << SIGSTOP] {
        assert_eq!(kill(me, bad), -1);
    }
    records();
    set(SIGUSR1, outer);
    assert_eq!(kill(me, SIGUSR1), 0);
    assert_eq!(SEEN.load(SeqCst), 21);
    assert_eq!(sigreturn(), -1);

    let mut ends = [0; 2];
    assert_eq!(pipe(&mut ends), 0);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        // A real illegal instruction takes the synchronous SIGILL path.
        unsafe { core::arch::asm!(".word 0", options(noreturn)) }
    }
    // EOF means the child released its last writer on exit. Its parent
    // still holds the zombie until waitpid, so a stale Weak would upgrade.
    assert_eq!(close(ends[1]), 0);
    assert_eq!(read(ends[0], &mut [0]), 0);
    assert_eq!(close(ends[0]), 0);
    assert_eq!(kill(child as usize, SIGUSR1), -1);
    wait(child, -SIGILL);
    let reused = fork();
    if reused == 0 {
        assert_eq!(
            set(SIGUSR1, replace_image).handler,
            outer as *const () as usize
        );
        kill(getpid() as usize, SIGUSR1);
        panic!("handler did not replace its image");
    }
    assert_eq!(child, reused);
    wait(reused, 0);
    println!("RV64 mask, action, sigreturn, fault and PID reuse OK");
    0
}
