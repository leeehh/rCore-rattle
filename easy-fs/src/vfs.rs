//! Concrete easy-fs adapters. Each mutation holds the mount lock from
//! lookup through synchronization. Inode cache locks never nest across
//! the directory and its children, which may share an inode block.
use super::{
    block_cache_sync_all, get_block_cache, BlockDevice, DirEntry, DiskInode, DiskInodeType,
    EasyFileSystem, DIRENT_SZ,
};
use crate::verified::{directory, vfs};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use spin::Mutex;

struct Component<'a>(&'a [u8]);

impl directory::Name for Component<'_> {
    fn length(&self) -> u64 {
        self.0.len() as u64
    }

    fn byte(&self, index: u64) -> u8 {
        self.0[index as usize]
    }
}

/// Accept a single UTF-8 component which fits the on-disk name field.
pub fn valid_name(name: &str) -> bool {
    directory::valid(&Component(name.as_bytes()))
}

struct Search<'a> {
    root: &'a DiskInode,
    device: &'a Arc<dyn BlockDevice>,
    name: &'a str,
}

impl directory::Slots for Search<'_> {
    fn length(&self) -> u64 {
        (self.root.size as usize / DIRENT_SZ) as u64
    }

    fn entry(&self, index: u64) -> (u32, bool) {
        let mut entry = DirEntry::empty();
        let pos = index as usize * DIRENT_SZ;
        assert_eq!(
            self.root.read_at(pos, entry.as_bytes_mut(), self.device),
            DIRENT_SZ
        );
        let id = entry.inode_id();
        (id, id != 0 && entry.name() == self.name)
    }
}

/// In-memory inode identity. Stamps belong to the mount and never
/// change the on-disk ABI. The root (ID 0) is never released.
pub struct Inode {
    block_id: usize,
    block_offset: usize,
    generation: u64,
    fs: Arc<Mutex<EasyFileSystem>>,
    block_device: Arc<dyn BlockDevice>,
}

fn stamp(fs: &EasyFileSystem, id: u32) -> u64 {
    fs.generations.get(&id).copied().unwrap_or(0)
}

impl Inode {
    pub(crate) fn new(
        block_id: u32,
        block_offset: usize,
        fs: Arc<Mutex<EasyFileSystem>>,
        block_device: Arc<dyn BlockDevice>,
    ) -> Self {
        Self {
            block_id: block_id as usize,
            block_offset,
            generation: 0,
            fs,
            block_device,
        }
    }

    fn child(&self, fs: &EasyFileSystem, id: u32) -> Arc<Self> {
        let (block_id, block_offset) = fs.get_disk_inode_pos(id);
        Arc::new(Self {
            block_id: block_id as usize,
            block_offset,
            generation: stamp(fs, id),
            fs: self.fs.clone(),
            block_device: self.block_device.clone(),
        })
    }

    fn id(&self, fs: &EasyFileSystem) -> u32 {
        fs.get_disk_inode_id(self.block_id as u32, self.block_offset)
    }

    fn current(&self, fs: &EasyFileSystem) -> bool {
        vfs::live(self.generation, stamp(fs, self.id(fs)))
    }

    /// The stamp captured at acquisition, for identity comparisons.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether this handle still denotes the original file.
    pub fn is_live(&self) -> bool {
        self.current(&self.fs.lock())
    }

    fn read_disk_inode<V>(&self, f: impl FnOnce(&DiskInode) -> V) -> V {
        get_block_cache(self.block_id, Arc::clone(&self.block_device))
            .lock()
            .read(self.block_offset, f)
    }

    fn modify_disk_inode<V>(&self, f: impl FnOnce(&mut DiskInode) -> V) -> V {
        get_block_cache(self.block_id, Arc::clone(&self.block_device))
            .lock()
            .modify(self.block_offset, f)
    }

    /// Return inode ID, hard link count and directory status for a live handle.
    pub fn try_stat(&self) -> Option<(u32, u32, bool)> {
        let fs = self.fs.lock();
        if !self.current(&fs) {
            return None;
        }
        let id = self.id(&fs);
        let directory = self.read_disk_inode(|d| d.is_dir());
        let links = if directory {
            1
        } else {
            self.regular_links(&fs, id)
        };
        Some((id, links, directory))
    }

    /// Current byte length, checked under the same lock as generation.
    pub fn try_size(&self) -> Option<usize> {
        let fs = self.fs.lock();
        self.current(&fs)
            .then(|| self.read_disk_inode(|disk| disk.size as usize))
    }

    fn scan(&self, name: &str, vacant: bool) -> (u64, u32) {
        self.read_disk_inode(|root| {
            directory::scan(
                &Search {
                    root,
                    device: &self.block_device,
                    name,
                },
                vacant,
            )
        })
    }

    /// Look up a single name in the root directory.
    pub fn find(&self, name: &str) -> Option<Arc<Inode>> {
        let fs = self.fs.lock();
        if self.id(&fs) != 0 || !valid_name(name) {
            return None;
        }
        let (_, id) = self.scan(name, false);
        (id != 0).then(|| self.child(&fs, id))
    }

    fn increase_size(&self, new_size: u32, disk: &mut DiskInode, fs: &mut EasyFileSystem) {
        if new_size <= disk.size {
            return;
        }
        let blocks = (0..disk.blocks_num_needed(new_size))
            .map(|_| fs.alloc_data())
            .collect();
        disk.increase_size(new_size, blocks, &self.block_device);
    }

    fn regular_links(&self, fs: &EasyFileSystem, id: u32) -> u32 {
        if id == 0 {
            return 0;
        }
        // The reference inode has no nlink field. Directory entries are
        // the authority, including after opening an existing disk image.
        let (block, offset) = fs.get_disk_inode_pos(0);
        get_block_cache(block as usize, self.block_device.clone())
            .lock()
            .read(offset, |root: &DiskInode| {
                let slots = Search {
                    root,
                    device: &self.block_device,
                    name: "",
                };
                use crate::verified::directory::Slots;
                (0..slots.length())
                    .filter(|i| slots.entry(*i).0 == id)
                    .count() as u32
            })
    }

    /// Create a regular file if the name is absent.
    pub fn create(&self, name: &str) -> Option<Arc<Inode>> {
        let mut fs = self.fs.lock();
        if self.id(&fs) != 0 || !valid_name(name) {
            return None;
        }
        let exists = self.scan(name, false).1 != 0;
        let slot = self.scan(name, true).0;
        let mut tx = Edit {
            dir: self,
            fs: &mut fs,
            name,
        };
        let id = vfs::add(&mut tx, true, exists, slot, 0, 0);
        (id != 0).then(|| self.child(&fs, id))
    }

    /// Link a new name to an existing file without allocating another inode.
    pub fn link(&self, old: &str, name: &str) -> Option<()> {
        let mut fs = self.fs.lock();
        if self.id(&fs) != 0 || !valid_name(old) || !valid_name(name) {
            return None;
        }
        let id = self.scan(old, false).1;
        let links = self.regular_links(&fs, id);
        let exists = self.scan(name, false).1 != 0;
        let slot = self.scan(name, true).0;
        let mut tx = Edit {
            dir: self,
            fs: &mut fs,
            name,
        };
        (vfs::add(&mut tx, false, exists, slot, id, links) != 0).then_some(())
    }

    /// Remove one name. Last unlink retires all handles before recycling.
    pub fn unlink(&self, name: &str) -> Option<()> {
        let mut fs = self.fs.lock();
        if self.id(&fs) != 0 || !valid_name(name) {
            return None;
        }
        let (slot, id) = self.scan(name, false);
        let links = self.regular_links(&fs, id);
        let generation = stamp(&fs, id);
        let mut tx = Edit {
            dir: self,
            fs: &mut fs,
            name,
        };
        vfs::remove(&mut tx, slot, id, links, generation).then_some(())
    }

    /// Enumerate active entries in disk order.
    pub fn ls(&self) -> Vec<String> {
        let fs = self.fs.lock();
        if self.id(&fs) != 0 {
            return Vec::new();
        }
        self.read_disk_inode(|disk| {
            let mut result = Vec::new();
            let mut entry = DirEntry::empty();
            for offset in (0..disk.size as usize).step_by(DIRENT_SZ) {
                assert_eq!(
                    disk.read_at(offset, entry.as_bytes_mut(), &self.block_device),
                    DIRENT_SZ
                );
                if entry.inode_id() != 0 {
                    result.push(String::from(entry.name()));
                }
            }
            result
        })
    }

    /// Read only if the original inode is still allocated.
    pub fn try_read_at(&self, offset: usize, buf: &mut [u8]) -> Option<usize> {
        let fs = self.fs.lock();
        if !self.current(&fs) {
            return None;
        }
        offset.checked_add(buf.len())?;
        Some(self.read_disk_inode(|disk| disk.read_at(offset, buf, &self.block_device)))
    }

    /// Host-side read with the original length-only API.
    pub fn read_at(&self, offset: usize, buf: &mut [u8]) -> usize {
        self.try_read_at(offset, buf).expect("invalid read")
    }

    /// Reject stale handles and oversized requests before changing the file.
    pub fn try_write_at(&self, offset: usize, buf: &[u8]) -> Option<usize> {
        let mut fs = self.fs.lock();
        if self.id(&fs) == 0 || !self.current(&fs) {
            return None;
        }
        if buf.is_empty() {
            return Some(0);
        }
        let (fits, end) = vfs::end(offset as u64, buf.len() as u64);
        if !fits {
            return None;
        }
        let size = self.modify_disk_inode(|disk| {
            self.increase_size(end as u32, disk, &mut fs);
            disk.write_at(offset, buf, &self.block_device)
        });
        block_cache_sync_all();
        Some(size)
    }

    /// Host-side write for the filesystem packer.
    pub fn write_at(&self, offset: usize, buf: &[u8]) -> usize {
        self.try_write_at(offset, buf).expect("invalid write")
    }

    /// Truncate in place. This preserves the file identity and all its names.
    pub fn clear(&self) {
        let mut fs = self.fs.lock();
        if self.id(&fs) == 0 || !self.current(&fs) {
            return;
        }
        self.modify_disk_inode(|disk| self.clear_inode_data(disk, &mut fs));
        block_cache_sync_all();
    }

    fn clear_inode_data(&self, disk: &mut DiskInode, fs: &mut EasyFileSystem) {
        let expected = DiskInode::total_blocks(disk.size);
        let blocks = disk.clear_size(&self.block_device);
        assert_eq!(blocks.len(), expected as usize);
        for block in blocks {
            fs.dealloc_data(block);
        }
    }
}

struct Edit<'a> {
    dir: &'a Inode,
    fs: &'a mut EasyFileSystem,
    name: &'a str,
}

impl vfs::Addition for Edit<'_> {
    fn initialize(&mut self) -> u32 {
        let id = self.fs.alloc_inode();
        let (block, offset) = self.fs.get_disk_inode_pos(id);
        get_block_cache(block as usize, self.dir.block_device.clone())
            .lock()
            .modify(offset, |disk: &mut DiskInode| {
                disk.initialize(DiskInodeType::File)
            });
        id
    }

    fn insert(&mut self, index: u64, id: u32) {
        let offset = index as usize * DIRENT_SZ;
        let entry = DirEntry::new(self.name, id);
        self.dir.modify_disk_inode(|root| {
            self.dir
                .increase_size((offset + DIRENT_SZ) as u32, root, self.fs);
            assert_eq!(
                root.write_at(offset, entry.as_bytes(), &self.dir.block_device),
                DIRENT_SZ
            );
        });
    }

    fn increment(&mut self, id: u32, count: u32) {
        assert_eq!(self.dir.regular_links(self.fs, id), count);
    }

    fn sync(&mut self) {
        block_cache_sync_all();
    }
}

impl vfs::Removal for Edit<'_> {
    fn erase(&mut self, index: u64) {
        let offset = index as usize * DIRENT_SZ;
        self.dir.modify_disk_inode(|root| {
            assert_eq!(
                root.write_at(offset, DirEntry::empty().as_bytes(), &self.dir.block_device),
                DIRENT_SZ
            );
        });
    }

    fn decrement(&mut self, id: u32, count: u32) {
        assert_eq!(self.dir.regular_links(self.fs, id), count);
    }

    fn retire(&mut self, id: u32, next: u64) {
        self.fs.generations.insert(id, next);
    }

    fn clear(&mut self, id: u32) {
        let (block, offset) = self.fs.get_disk_inode_pos(id);
        get_block_cache(block as usize, self.dir.block_device.clone())
            .lock()
            .modify(offset, |disk: &mut DiskInode| {
                self.dir.clear_inode_data(disk, self.fs)
            });
    }

    fn free(&mut self, id: u32) {
        self.fs.dealloc_inode(id);
    }

    fn sync(&mut self) {
        block_cache_sync_all();
    }
}
