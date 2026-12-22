//! Exercise the deployed adapters on one mounted in-memory device.
use easy_fs::{valid_name, BlockDevice, EasyFileSystem, BLOCK_SZ};
use std::sync::{Arc, Mutex};

struct Volume(Mutex<Vec<[u8; BLOCK_SZ]>>);

impl BlockDevice for Volume {
    fn read_block(&self, id: usize, dst: &mut [u8]) {
        dst.copy_from_slice(&self.0.lock().unwrap()[id]);
    }
    fn write_block(&self, id: usize, src: &[u8]) {
        self.0.lock().unwrap()[id].copy_from_slice(src);
    }
}

#[test]
fn names_and_generations() {
    let blocks = 4096;
    let volume = Arc::new(Volume(Mutex::new(vec![[0; BLOCK_SZ]; blocks])));
    let mount = EasyFileSystem::create(volume, blocks as u32, 1);
    let root = EasyFileSystem::root_inode(&mount);
    for invalid in [
        "",
        ".",
        "..",
        "a/b",
        "a\0b",
        &"字".repeat(10),
        &"x".repeat(28),
    ] {
        assert!(!valid_name(invalid));
        assert!(root.create(invalid).is_none());
    }
    let name = "字".repeat(9);
    let old = root.create(&name).unwrap();
    assert!(root.create(&name).is_none());
    assert!(root.link(&name, &name).is_none());
    assert!(root.link(&name, &"x".repeat(28)).is_none());
    assert!(root.link("missing", "alias").is_none());
    root.link(&name, "alias").unwrap();
    let alias = root.find("alias").unwrap();
    let (id, links, directory) = alias.try_stat().unwrap();
    assert_eq!((links, directory), (2, false));
    assert_eq!(old.try_write_at(0, b"abc"), Some(3));
    assert!(alias.try_write_at(8_468_480, b"x").is_none());
    assert_eq!(alias.try_write_at(8_468_480, &[]), Some(0));
    assert_eq!(old.try_size(), Some(3));
    root.unlink(&name).unwrap();
    assert_eq!(old.try_stat(), Some((id, 1, false)));
    let mut bytes = [0; 3];
    assert_eq!(old.try_read_at(0, &mut bytes), Some(3));
    assert_eq!(&bytes, b"abc");
    root.create("first").unwrap();
    assert_eq!(root.ls(), ["first", "alias"]);
    root.unlink("alias").unwrap();
    assert!(root.unlink("alias").is_none());
    assert!(!alias.is_live());
    let next = root.create("new").unwrap();
    assert_eq!(next.try_stat(), Some((id, 1, false)));
    assert_eq!(next.generation(), old.generation() + 1);
    assert_eq!(next.try_write_at(0, b"xyz"), Some(3));
    for stale in [old, alias] {
        assert_eq!(stale.try_stat(), None);
        assert_eq!(stale.try_size(), None);
        assert_eq!(stale.try_read_at(0, &mut bytes), None);
        assert_eq!(&bytes, b"abc");
        assert_eq!(stale.try_write_at(0, b"bad"), None);
        stale.clear();
    }
    assert_eq!(next.try_read_at(0, &mut bytes), Some(3));
    assert_eq!(&bytes, b"xyz");
}
