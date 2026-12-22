//! Bind verified signal decisions to a live TCB and its user mappings.
use super::process::DirectBytes;
use crate::kernel::record;
use crate::platform::{
    mm::PageTable,
    task::{current_task, current_user_token, lookup},
};

pub(super) fn sys_kill(pid: usize, number: u64) -> isize {
    let Some(target) = lookup(pid) else {
        return -1;
    };
    let mut task = target.inner_exclusive_access();
    if task.signals.send(number) {
        0
    } else {
        -1
    }
}

#[inline(never)]
pub(super) fn sys_sigprocmask(mask: u32) -> isize {
    current_task()
        .unwrap()
        .inner_exclusive_access()
        .signals
        .replace_mask(mask) as isize
}

pub(super) fn sys_sigaction(number: u64, new: usize, old: usize) -> isize {
    let tree = PageTable::from_token(current_user_token());
    let task = current_task().unwrap();
    let mut inner = task.inner_exclusive_access();
    if record::exchange(
        &tree,
        &DirectBytes,
        &mut DirectBytes,
        &mut inner.signals,
        tree.root(),
        number,
        new as u64,
        old as u64,
    ) {
        0
    } else {
        -1
    }
}

#[inline(never)]
pub(super) fn sys_sigreturn() -> isize {
    let task = current_task().unwrap();
    let mut inner = task.inner_exclusive_access();
    let frame = inner.get_trap_cx();
    inner.signals.restore(frame) as isize
}
