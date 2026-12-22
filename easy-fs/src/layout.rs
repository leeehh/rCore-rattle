use super::{get_block_cache, BlockDevice, BLOCK_SZ};
use crate::verified::{inode, layout};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt::{Debug, Formatter, Result};

/// Magic number for sanity check
const EFS_MAGIC: u32 = 0x3b800001;
/// Direct block pointers; reserve one word for nlink to keep inodes 128 bytes.
const INODE_DIRECT_COUNT: usize = 27;
/// The max length of inode name
const NAME_LENGTH_LIMIT: usize = 27;
/// Super block of a filesystem
#[repr(C)]
pub struct SuperBlock {
    magic: u32,
    pub total_blocks: u32,
    pub inode_bitmap_blocks: u32,
    pub inode_area_blocks: u32,
    pub data_bitmap_blocks: u32,
    pub data_area_blocks: u32,
}

impl Debug for SuperBlock {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.debug_struct("SuperBlock")
            .field("total_blocks", &self.total_blocks)
            .field("inode_bitmap_blocks", &self.inode_bitmap_blocks)
            .field("inode_area_blocks", &self.inode_area_blocks)
            .field("data_bitmap_blocks", &self.data_bitmap_blocks)
            .field("data_area_blocks", &self.data_area_blocks)
            .finish()
    }
}

impl SuperBlock {
    /// Initialize a super block
    pub fn initialize(
        &mut self,
        total_blocks: u32,
        inode_bitmap_blocks: u32,
        inode_area_blocks: u32,
        data_bitmap_blocks: u32,
        data_area_blocks: u32,
    ) {
        *self = Self {
            magic: EFS_MAGIC,
            total_blocks,
            inode_bitmap_blocks,
            inode_area_blocks,
            data_bitmap_blocks,
            data_area_blocks,
        }
    }
    /// Check if a super block is valid using efs magic
    pub fn is_valid(&self) -> bool {
        self.magic == EFS_MAGIC
    }
}
/// Type of a disk inode
#[derive(PartialEq)]
pub enum DiskInodeType {
    File,
    Directory,
}

/// A indirect block
type IndirectBlock = [u32; BLOCK_SZ / 4];
/// A data block
type DataBlock = [u8; BLOCK_SZ];
/// A disk inode
#[repr(C)]
pub struct DiskInode {
    pub size: u32,
    /// Number of directory entries referring to this inode.
    pub nlink: u32,
    pub direct: [u32; INODE_DIRECT_COUNT],
    pub indirect1: u32,
    pub indirect2: u32,
    type_: DiskInodeType,
}

impl DiskInode {
    /// Initialize a disk inode, as well as all direct inodes under it
    /// indirect1 and indirect2 block are allocated only when they are needed
    pub fn initialize(&mut self, type_: DiskInodeType) {
        self.size = 0;
        self.nlink = 1;
        self.direct.iter_mut().for_each(|v| *v = 0);
        self.indirect1 = 0;
        self.indirect2 = 0;
        self.type_ = type_;
    }
    /// Whether this inode is a directory
    pub fn is_dir(&self) -> bool {
        self.type_ == DiskInodeType::Directory
    }
    /// Whether this inode is a file
    #[allow(unused)]
    pub fn is_file(&self) -> bool {
        self.type_ == DiskInodeType::File
    }
    /// Count only data blocks.
    pub fn data_blocks(&self) -> u32 {
        layout::sectors(self.size as u64) as u32
    }

    /// Count data and index blocks.
    pub fn total_blocks(size: u32) -> u32 {
        assert!(size <= 8467968);
        layout::physical(layout::sectors(size as u64)) as u32
    }

    pub fn blocks_num_needed(&self, new_size: u32) -> u32 {
        assert!(new_size >= self.size);
        Self::total_blocks(new_size) - Self::total_blocks(self.size)
    }

    fn indexed(device: &Arc<dyn BlockDevice>, id: u32, col: u64) -> u32 {
        get_block_cache(id as usize, device.clone())
            .lock()
            .read(0, |table: &IndirectBlock| table[col as usize])
    }

    // Each operation holds just one index-block lock at a time.
    fn parent(&self, slot: Slot, device: &Arc<dyn BlockDevice>) -> u32 {
        match slot.0 {
            1 => self.indirect1,
            2 => self.indirect2,
            3 => Self::indexed(device, self.indirect2, slot.1),
            _ => unreachable!(),
        }
    }
    fn at(&self, slot: Slot, device: &Arc<dyn BlockDevice>) -> u32 {
        match slot {
            (0, _, 27) => self.indirect1,
            (0, _, 28) => self.indirect2,
            (0, _, i) => self.direct[i as usize],
            _ => Self::indexed(device, self.parent(slot, device), slot.2),
        }
    }
    fn install(&mut self, slot: Slot, device: &Arc<dyn BlockDevice>, id: u32) {
        match slot {
            (0, _, 27) => self.indirect1 = id,
            (0, _, 28) => self.indirect2 = id,
            (0, _, i) => self.direct[i as usize] = id,
            _ => {
                let block = self.parent(slot, device);
                get_block_cache(block as usize, device.clone())
                    .lock()
                    .modify(0, |table: &mut IndirectBlock| table[slot.2 as usize] = id);
            }
        }
    }
    pub fn get_block_id(&self, inner_id: u32, device: &Arc<dyn BlockDevice>) -> u32 {
        assert!(inner_id < self.data_blocks());
        self.at(layout::leaf(inner_id as u64), device)
    }

    pub fn increase_size(
        &mut self,
        new_size: u32,
        new_blocks: Vec<u32>,
        device: &Arc<dyn BlockDevice>,
    ) {
        assert_eq!(new_blocks.len(), self.blocks_num_needed(new_size) as usize);
        let start = self.data_blocks() as u64;
        let end = layout::sectors(new_size as u64);
        let mut op = Build {
            inode: self,
            device,
            pending: new_blocks.into_iter(),
        };
        inode::visit(&mut op, start, end);
        assert!(op.pending.next().is_none());
        self.size = new_size;
    }

    /// First collect all index and data blocks, then detach the tree.
    /// The caller owns the entire list until it finishes releasing it.
    pub fn clear_size(&mut self, device: &Arc<dyn BlockDevice>) -> Vec<u32> {
        let end = self.data_blocks() as u64;
        let mut op = Collect {
            inode: self,
            device,
            ids: Vec::new(),
        };
        inode::visit(&mut op, 0, end);
        let ids = op.ids;
        self.direct.fill(0);
        self.indirect1 = 0;
        self.indirect2 = 0;
        self.size = 0;
        ids
    }

    pub fn read_at(&self, offset: usize, buf: &mut [u8], device: &Arc<dyn BlockDevice>) -> usize {
        let n = buf.len() as u64;
        let mut io = Io {
            inode: self,
            device,
            bytes: Buffer::Read(buf),
        };
        inode::transfer(&mut io, self.size as u64, offset as u64, n) as usize
    }

    pub fn write_at(&mut self, offset: usize, buf: &[u8], device: &Arc<dyn BlockDevice>) -> usize {
        let mut io = Io {
            inode: self,
            device,
            bytes: Buffer::Write(buf),
        };
        inode::transfer(&mut io, self.size as u64, offset as u64, buf.len() as u64) as usize
    }
}

type Slot = (u8, u64, u64);
struct Build<'a> {
    inode: &'a mut DiskInode,
    device: &'a Arc<dyn BlockDevice>,
    pending: alloc::vec::IntoIter<u32>,
}
impl inode::Tree for Build<'_> {
    fn visit(&mut self, slot: Slot) {
        self.inode
            .install(slot, self.device, self.pending.next().unwrap());
    }
}
struct Collect<'a> {
    inode: &'a DiskInode,
    device: &'a Arc<dyn BlockDevice>,
    ids: Vec<u32>,
}
impl inode::Tree for Collect<'_> {
    fn visit(&mut self, slot: Slot) {
        self.ids.push(self.inode.at(slot, self.device));
    }
}
enum Buffer<'a> {
    Read(&'a mut [u8]),
    Write(&'a [u8]),
}
struct Io<'a> {
    inode: &'a DiskInode,
    device: &'a Arc<dyn BlockDevice>,
    bytes: Buffer<'a>,
}
impl inode::Transfer for Io<'_> {
    fn fragment(&mut self, block: u64, offset: u64, position: u64, count: u64) {
        let id = self.inode.get_block_id(block as u32, self.device);
        let cache = get_block_cache(id as usize, self.device.clone());
        let sector = offset as usize..(offset + count) as usize;
        let user = position as usize..(position + count) as usize;
        match &mut self.bytes {
            Buffer::Read(output) => cache.lock().read(0, |data: &DataBlock| {
                output[user].copy_from_slice(&data[sector])
            }),
            Buffer::Write(input) => cache.lock().modify(0, |data: &mut DataBlock| {
                data[sector].copy_from_slice(&input[user])
            }),
        }
    }
}
/// A directory entry
#[repr(C)]
pub struct DirEntry {
    name: [u8; NAME_LENGTH_LIMIT + 1],
    inode_id: u32,
}
/// Size of a directory entry
pub const DIRENT_SZ: usize = 32;

impl DirEntry {
    /// Create an empty directory entry
    pub fn empty() -> Self {
        Self {
            name: [0u8; NAME_LENGTH_LIMIT + 1],
            inode_id: 0,
        }
    }
    /// Crate a directory entry from name and inode number
    pub fn new(name: &str, inode_id: u32) -> Self {
        assert!(name.len() <= NAME_LENGTH_LIMIT);
        let mut bytes = [0u8; NAME_LENGTH_LIMIT + 1];
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        Self {
            name: bytes,
            inode_id,
        }
    }
    /// Serialize into bytes
    pub fn as_bytes(&self) -> &[u8] {
        unsafe { core::slice::from_raw_parts(self as *const _ as usize as *const u8, DIRENT_SZ) }
    }
    /// Serialize into mutable bytes
    pub fn as_bytes_mut(&mut self) -> &mut [u8] {
        unsafe { core::slice::from_raw_parts_mut(self as *mut _ as usize as *mut u8, DIRENT_SZ) }
    }
    /// Get name of the entry
    pub fn name(&self) -> &str {
        let len = self.name.iter().position(|b| *b == 0).unwrap();
        core::str::from_utf8(&self.name[..len]).unwrap()
    }
    /// Get inode number of the entry
    pub fn inode_id(&self) -> u32 {
        self.inode_id
    }
}
