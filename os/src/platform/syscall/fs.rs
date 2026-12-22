//! RV64 adapters. Only page-local slices exist while the validated user
//! mapping and the open description are held stable on the single hart.
use super::process::DirectBytes;
use crate::hal::{fs::Path, walk::Output};
use crate::kernel::{
    fs::{fd, inode, open, pipe, stdio},
    mm::walk,
};
use crate::platform::{
    fs::{open_file, File, Pipe},
    mm::PageTable,
    sbi,
    task::{current_process, current_task, current_user_token, suspend_current_and_run_next},
};
use alloc::{string::String, sync::Arc};

struct Name([u8; 27]);
impl Path for Name {
    fn load(&self, pa: u64) -> u8 {
        // SAFETY: shared path() requires a readable user translation.
        unsafe { (pa as *const u8).read_volatile() }
    }
    fn put(&mut self, i: u64, byte: u8) {
        self.0[i as usize] = byte;
    }
}

pub(super) fn name(addr: usize) -> Option<String> {
    let tree = PageTable::from_token(current_user_token());
    let mut buf = Name([0; 27]);
    let n = open::path(&tree, &mut buf, tree.root(), addr as u64);
    let text = core::str::from_utf8(&buf.0[..n as usize]).ok()?;
    easy_fs::valid_name(text).then(|| String::from(text))
}

pub(super) fn sys_open(addr: usize, flags: u32) -> isize {
    let Some(file) = name(addr).and_then(|path| open_file(&path, flags)) else {
        return -1;
    };
    current_process()
        .inner_exclusive_access()
        .files
        .publish(file)
}

pub(super) fn sys_dup(fd: usize) -> isize {
    current_process()
        .inner_exclusive_access()
        .files
        .duplicate(fd)
}

pub(super) fn sys_pipe(addr: usize) -> isize {
    let tree = PageTable::from_token(current_user_token());
    let task = current_process();
    let mut inner = task.inner_exclusive_access();
    if inner.files.pipe(&tree, &mut DirectBytes, addr as u64) {
        0
    } else {
        -1
    }
}

pub(super) fn sys_close(index: usize) -> isize {
    let task = current_process();
    let mut inner = task.inner_exclusive_access();
    if fd::close(&mut inner.files, index as u64) {
        0
    } else {
        -1
    }
}

fn file(index: usize) -> Option<Arc<File>> {
    current_process().inner_exclusive_access().files.get(index)
}

struct Console;
impl Output for Console {
    fn fragment(&mut self, pa: u64, n: u64) {
        // SAFETY: write() checked the entire source and split at page ends.
        sbi::put_bytes(unsafe { core::slice::from_raw_parts(pa as *const u8, n as usize) });
    }
}

struct Transfer<'a> {
    inode: &'a easy_fs::Inode,
    offset: u64,
    writing: bool,
}

impl Output for Transfer<'_> {
    fn fragment(&mut self, pa: u64, n: u64) {
        // SAFETY: transfer checked all U/R or U/W pages first. The
        // length is bounded by EOF for reads. No borrow crosses a switch.
        let done = if self.writing {
            let bytes = unsafe { core::slice::from_raw_parts(pa as *const u8, n as usize) };
            self.inode.try_write_at(self.offset as usize, bytes)
        } else {
            let bytes = unsafe { core::slice::from_raw_parts_mut(pa as *mut u8, n as usize) };
            self.inode.try_read_at(self.offset as usize, bytes)
        };
        assert_eq!(done, Some(n as usize));
        self.offset = inode::advance(self.offset, n);
    }
}

pub(super) fn sys_transfer(index: usize, addr: usize, len: usize, writing: bool) -> isize {
    let Some(file) = file(index) else {
        return -1;
    };
    let va = addr as u64;
    let len = len as u64;
    let tree = PageTable::from_token(current_user_token());
    match file.as_ref() {
        File::Stdin => {
            if !stdio::accepts(true, writing, len) {
                return -1;
            }
            drop(tree);
            drop(file);
            loop {
                // Always translate again after returning from idle.
                let result = {
                    let view = PageTable::from_token(current_user_token());
                    stdio::input(&view, &mut DirectBytes, view.root(), va, &mut sbi::Console)
                };
                if result != 0 {
                    return result as isize;
                }
                suspend_current_and_run_next();
            }
        }
        File::Stdout => {
            if stdio::accepts(false, writing, len)
                && walk::write(&tree, &mut Console, tree.root(), va, len)
            {
                len as isize
            } else {
                -1
            }
        }
        File::Pipe { writing: end, .. } => {
            if !pipe::admit(&tree, tree.root(), va, len, *end, writing) {
                return -1;
            }
            drop(tree);
            transfer_pipe(file, va, len, writing)
        }
        File::Regular {
            readable,
            writable,
            inode,
            offset,
        } => {
            let mut cursor = offset.exclusive_access();
            if !inode::allowed(writing, *readable, *writable, *cursor, len) {
                return -1;
            }
            let Some(size) = inode.try_size() else {
                return -1;
            };
            let mut io = Transfer {
                inode,
                offset: *cursor,
                writing,
            };
            let (ok, count) = inode::transfer(
                &tree,
                &mut io,
                tree.root(),
                va,
                len,
                writing,
                size as u64,
                *cursor,
            );
            if !ok {
                return -1;
            }
            *cursor = inode::advance(*cursor, count);
            count as isize
        }
    }
}

fn transfer_pipe(mut file: Arc<File>, va: u64, len: u64, writing: bool) -> isize {
    let mut done = 0;
    loop {
        let (result, next) = {
            let view = PageTable::from_token(current_user_token());
            let File::Pipe { state, .. } = file.as_ref() else {
                unreachable!()
            };
            let mut guard = state.exclusive_access();
            let Pipe {
                ring,
                cells,
                writer,
            } = &mut *guard;
            pipe::step(
                &view,
                &mut DirectBytes,
                view.root(),
                va,
                len,
                done,
                writing,
                writer.strong_count() != 0,
                ring,
                cells,
            )
        };
        match result {
            pipe::WAIT => {
                // Move the handle off the kernel stack. A sibling may close
                // the FD, reuse its number or terminate the whole process.
                let old = current_task()
                    .unwrap()
                    .inner_exclusive_access()
                    .pipe_call
                    .replace(file);
                assert!(old.is_none());
                suspend_current_and_run_next();
                file = current_task()
                    .unwrap()
                    .inner_exclusive_access()
                    .pipe_call
                    .take()
                    .unwrap();
            }
            pipe::MOVE if next < len => done = next,
            pipe::MOVE | pipe::DONE => return next as isize,
            _ => return -1,
        }
    }
}
