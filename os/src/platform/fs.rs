//! Root directory and owning file references for the single-hart RV64 kernel.
use super::{drivers::BLOCK_DEVICE, sync::UPSafeCell};
use crate::hal::fs::{CloneTable, Table};
use crate::kernel::fs::{fd, open, pipe};
use alloc::{
    sync::{Arc, Weak},
    vec,
    vec::Vec,
};
use easy_fs::{EasyFileSystem, Inode};
use lazy_static::lazy_static;

lazy_static! {
    pub(crate) static ref ROOT: Arc<Inode> = {
        let disk = EasyFileSystem::open(BLOCK_DEVICE.clone());
        Arc::new(EasyFileSystem::root_inode(&disk))
    };
}

pub(super) fn list_apps() {
    println!("/**** APPS ****");
    for name in ROOT.ls() {
        println!("{}", name);
    }
    println!("**************/");
}

/// Executables come from an ordinary directory lookup. Do not publish
/// an FD for the kernel's transient reference. Validate the same snapshot
/// passed to the loader before creating or replacing any address space.
pub(super) fn image(name: &str) -> Option<Vec<u8>> {
    let inode = ROOT.find(name)?;
    let size = inode.try_size()?;
    if size < 64 {
        return None;
    }
    let mut bytes = vec![0; size];
    if inode.try_read_at(0, &mut bytes)? != size || !super::mm::MemorySet::valid_elf(&bytes) {
        return None;
    }
    Some(bytes)
}

pub(crate) enum File {
    Stdin,
    Stdout,
    Pipe {
        writing: bool,
        state: Arc<UPSafeCell<Pipe>>,
    },
    Regular {
        readable: bool,
        writable: bool,
        inode: Arc<Inode>,
        offset: UPSafeCell<u64>,
    },
}

pub(super) fn open_file(name: &str, flags: u32) -> Option<Arc<File>> {
    let found = ROOT.find(name);
    let (action, readable, writable) = open::intent(flags, found.is_some());
    let inode = match action {
        1 => found?,
        2 => ROOT.create(name)?,
        3 => {
            let inode = found?;
            inode.clear();
            inode
        }
        _ => return None,
    };
    Some(Arc::new(File::Regular {
        readable,
        writable,
        inode,
        // SAFETY: one hart, no blocking calls while holding the offset.
        offset: unsafe { UPSafeCell::new(0) },
    }))
}

pub(crate) struct Pipe {
    pub(super) ring: pipe::Ring,
    pub(super) cells: [u8; 32],
    // Held by the pipe without contributing to writer liveness. All dup,
    // fork and in-flight I/O references share the same File allocation.
    pub(super) writer: Weak<File>,
}

impl crate::hal::fs::Cells for [u8; 32] {
    fn get(&self, index: u64) -> u8 {
        self[index as usize]
    }
    fn set(&mut self, index: u64, byte: u8) {
        self[index as usize] = byte;
    }
}

type Slot = Option<Arc<File>>;

pub(crate) struct Files {
    slots: Vec<Slot>,
    pending: Slot,
    queued: Slot,
}

impl Files {
    pub(super) fn standard() -> Self {
        Self {
            slots: vec![
                Some(Arc::new(File::Stdin)),
                Some(Arc::new(File::Stdout)),
                Some(Arc::new(File::Stdout)),
            ],
            pending: None,
            queued: None,
        }
    }

    pub(super) fn get(&self, index: usize) -> Slot {
        self.slots.get(index)?.clone()
    }

    pub(super) fn publish(&mut self, file: Arc<File>) -> isize {
        assert!(self.pending.is_none());
        self.pending = Some(file);
        fd::publish(self) as isize
    }

    pub(super) fn duplicate(&mut self, fd: usize) -> isize {
        self.pending = self.get(fd);
        fd::duplicate(self, fd as u64) as isize
    }

    pub(super) fn pipe(
        &mut self,
        tree: &super::mm::PageTable,
        bytes: &mut impl crate::hal::walk::UserBytes,
        va: u64,
    ) -> bool {
        // SAFETY: single hart. A Pipe borrow ends before any suspension.
        let state = Arc::new(unsafe {
            UPSafeCell::new(Pipe {
                ring: pipe::empty(),
                cells: [0; 32],
                writer: Weak::new(),
            })
        });
        let writer = Arc::new(File::Pipe {
            writing: true,
            state: state.clone(),
        });
        state.exclusive_access().writer = Arc::downgrade(&writer);
        self.pending = Some(Arc::new(File::Pipe {
            writing: false,
            state,
        }));
        self.queued = Some(writer);
        let (ok, _, _) = pipe::create(tree, bytes, tree.root(), va, self);
        if !ok {
            // Neither endpoint was published.
            self.pending = None;
            self.queued = None;
        }
        ok
    }

    pub(super) fn inherit(&self) -> Self {
        let mut copy = CopySlots {
            parent: &self.slots,
            child: Vec::with_capacity(self.slots.len()),
        };
        fd::inherit(&mut copy);
        Self {
            slots: copy.child,
            pending: None,
            queued: None,
        }
    }
}

struct CopySlots<'a> {
    parent: &'a [Slot],
    child: Vec<Slot>,
}

impl CloneTable for CopySlots<'_> {
    fn len(&self) -> u64 {
        self.parent.len() as u64
    }
    fn append(&mut self, index: u64) {
        self.child.push(self.parent[index as usize].clone());
    }
}

impl Table for Files {
    fn len(&self) -> u64 {
        self.slots.len() as u64
    }
    fn occupied(&self, index: u64) -> bool {
        self.slots[index as usize].is_some()
    }
    fn install(&mut self, index: u64) {
        if index as usize == self.slots.len() {
            self.slots.push(None);
        }
        self.slots[index as usize] = self.pending.take();
        self.pending = self.queued.take();
    }
    fn remove(&mut self, index: u64) {
        self.slots[index as usize] = None;
    }
    fn clear(&mut self) {
        self.slots.clear();
    }
}
