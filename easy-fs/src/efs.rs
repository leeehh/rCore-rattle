use super::{
    block_cache_sync_all, get_block_cache, Bitmap, BlockDevice, DiskInode, DiskInodeType, Inode,
    SuperBlock,
};
use crate::verified::layout;
use crate::BLOCK_SZ;
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use spin::Mutex;
///An easy file system on block
pub struct EasyFileSystem {
    ///Real device
    pub block_device: Arc<dyn BlockDevice>,
    ///Inode bitmap
    pub inode_bitmap: Bitmap,
    ///Data bitmap
    pub data_bitmap: Bitmap,
    inode_area_start_block: u32,
    data_area_start_block: u32,
    pub(crate) generations: BTreeMap<u32, u64>,
}

type DataBlock = [u8; BLOCK_SZ];
/// An easy fs over a block device
impl EasyFileSystem {
    /// A data block of block size
    pub fn create(
        block_device: Arc<dyn BlockDevice>,
        total_blocks: u32,
        inode_bitmap_blocks: u32,
    ) -> Arc<Mutex<Self>> {
        assert_eq!(core::mem::size_of::<DiskInode>(), 128);
        let bitmap = inode_bitmap_blocks as u64;
        assert!(bitmap > 0 && bitmap <= 0x100000 && bitmap * 1025 + 1 < total_blocks as u64);
        let (nodes, maps, usable) = layout::geometry(total_blocks as u64, bitmap);
        let inode_area_blocks = nodes as u32;
        let data_bitmap_blocks = maps as u32;
        let data_area_blocks = usable as u32;
        let inode_total_blocks = inode_bitmap_blocks + inode_area_blocks;
        let inode_bitmap = Bitmap::new(1, inode_bitmap_blocks as usize * 4096);
        let data_bitmap = Bitmap::new(1 + inode_total_blocks as usize, usable as usize);
        let mut efs = Self {
            generations: BTreeMap::new(),
            block_device: Arc::clone(&block_device),
            inode_bitmap,
            data_bitmap,
            inode_area_start_block: 1 + inode_bitmap_blocks,
            data_area_start_block: 1 + inode_total_blocks + data_bitmap_blocks,
        };
        // clear all blocks
        for i in 0..total_blocks {
            get_block_cache(i as usize, Arc::clone(&block_device))
                .lock()
                .modify(0, |data_block: &mut DataBlock| {
                    for byte in data_block.iter_mut() {
                        *byte = 0;
                    }
                });
        }
        // initialize SuperBlock
        get_block_cache(0, Arc::clone(&block_device)).lock().modify(
            0,
            |super_block: &mut SuperBlock| {
                super_block.initialize(
                    total_blocks,
                    inode_bitmap_blocks,
                    inode_area_blocks,
                    data_bitmap_blocks,
                    data_area_blocks,
                );
            },
        );
        // write back immediately
        // create a inode for root node "/"
        assert_eq!(efs.alloc_inode(), 0);
        let (root_inode_block_id, root_inode_offset) = efs.get_disk_inode_pos(0);
        get_block_cache(root_inode_block_id as usize, Arc::clone(&block_device))
            .lock()
            .modify(root_inode_offset, |disk_inode: &mut DiskInode| {
                disk_inode.initialize(DiskInodeType::Directory);
            });
        block_cache_sync_all();
        Arc::new(Mutex::new(efs))
    }
    /// Open a block device as a filesystem
    pub fn open(block_device: Arc<dyn BlockDevice>) -> Arc<Mutex<Self>> {
        // read SuperBlock
        get_block_cache(0, Arc::clone(&block_device))
            .lock()
            .read(0, |super_block: &SuperBlock| {
                assert!(super_block.is_valid(), "Error loading EFS!");
                let bitmap = super_block.inode_bitmap_blocks as u64;
                let total = super_block.total_blocks as u64;
                assert!(bitmap > 0 && bitmap <= 0x100000 && bitmap * 1025 + 1 < total);
                assert_eq!(
                    layout::geometry(total, bitmap),
                    (
                        super_block.inode_area_blocks as u64,
                        super_block.data_bitmap_blocks as u64,
                        super_block.data_area_blocks as u64
                    )
                );
                let inode_total_blocks =
                    super_block.inode_bitmap_blocks + super_block.inode_area_blocks;
                let efs = Self {
                    generations: BTreeMap::new(),
                    block_device,
                    inode_bitmap: Bitmap::new(1, super_block.inode_bitmap_blocks as usize * 4096),
                    data_bitmap: Bitmap::new(
                        (1 + inode_total_blocks) as usize,
                        super_block.data_area_blocks as usize,
                    ),
                    inode_area_start_block: 1 + super_block.inode_bitmap_blocks,
                    data_area_start_block: 1 + inode_total_blocks + super_block.data_bitmap_blocks,
                };
                Arc::new(Mutex::new(efs))
            })
    }
    /// Get the root inode of the filesystem
    pub fn root_inode(efs: &Arc<Mutex<Self>>) -> Inode {
        let block_device = Arc::clone(&efs.lock().block_device);
        // acquire efs lock temporarily
        let (block_id, block_offset) = efs.lock().get_disk_inode_pos(0);
        // release efs lock
        Inode::new(block_id, block_offset, Arc::clone(efs), block_device)
    }
    /// Get inode by id
    pub fn get_disk_inode_pos(&self, inode_id: u32) -> (u32, usize) {
        assert!((inode_id as usize) < self.inode_bitmap.maximum());
        let (block, offset) = layout::position(self.inode_area_start_block as u64, inode_id as u64);
        (block as u32, offset as usize)
    }
    /// Recover an inode ID from its block number and offset.
    pub fn get_disk_inode_id(&self, block_id: u32, block_offset: usize) -> u32 {
        assert!((self.inode_area_start_block..self.data_bitmap_start()).contains(&block_id));
        assert!(block_offset < BLOCK_SZ && block_offset % 128 == 0);
        layout::identify(
            self.inode_area_start_block as u64,
            block_id as u64,
            block_offset as u64,
        ) as u32
    }
    fn data_bitmap_start(&self) -> u32 {
        self.inode_area_start_block + (self.inode_bitmap.maximum() / 4) as u32
    }
    /// Get data block by id
    pub fn get_data_block_id(&self, data_block_id: u32) -> u32 {
        let (ok, sector) = layout::sector(
            self.data_area_start_block as u64,
            self.data_bitmap.maximum() as u64,
            data_block_id as u64,
        );
        assert!(ok);
        sector as u32
    }
    /// Allocate a new inode
    pub fn alloc_inode(&mut self) -> u32 {
        self.inode_bitmap.alloc(&self.block_device).unwrap() as u32
    }

    /// Return an inode ID to the bitmap after its data has been cleared.
    pub fn dealloc_inode(&mut self, inode_id: u32) {
        self.inode_bitmap
            .dealloc(&self.block_device, inode_id as usize);
    }

    /// Allocate a data block
    pub fn alloc_data(&mut self) -> u32 {
        self.get_data_block_id(
            self.data_bitmap
                .alloc(&self.block_device)
                .expect("data area full") as u32,
        )
    }
    /// Deallocate a data block
    pub fn dealloc_data(&mut self, block_id: u32) {
        let (ok, relative) = layout::relative(
            self.data_area_start_block as u64,
            self.data_bitmap.maximum() as u64,
            block_id as u64,
        );
        assert!(ok);
        get_block_cache(block_id as usize, Arc::clone(&self.block_device))
            .lock()
            .modify(0, |data_block: &mut DataBlock| {
                data_block.iter_mut().for_each(|p| {
                    *p = 0;
                })
            });
        self.data_bitmap
            .dealloc(&self.block_device, relative as usize)
    }
}
