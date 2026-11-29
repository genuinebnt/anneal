//! The public API, used the way a reader would use it: format a disk, work with files and directories, unmount,
//! mount again and check the result.

use toy_filesystem::{BS, Fs, FsError, Geometry, Kind, MemDisk};

fn small_fs() -> Fs<MemDisk> {
    let g = Geometry {
        total_blocks: 512,
        inode_count: 64,
        journal_blocks: 64,
    };
    Fs::format(MemDisk::new(512), &g).unwrap()
}

#[test]
fn files_and_directories_survive_a_remount() {
    let mut fs = small_fs();
    fs.mkdir("/etc").unwrap();
    fs.create("/etc/hosts").unwrap();
    fs.write("/etc/hosts", 0, b"127.0.0.1 localhost\n").unwrap();
    fs.link("/etc/hosts", "/hosts").unwrap();

    let mut fs = Fs::mount(fs.into_device()).unwrap();
    assert_eq!(fs.read("/hosts", 0, 100).unwrap(), b"127.0.0.1 localhost\n");
    let st = fs.stat("/etc/hosts").unwrap();
    assert_eq!((st.kind, st.nlink, st.size), (Kind::File, 2, 20));
    assert_eq!(fs.readdir("/").unwrap().len(), 2);
    assert!(fs.fsck(false).unwrap().is_clean());
}

#[test]
fn errors_are_typed_values() {
    let mut fs = small_fs();
    fs.mkdir("/d").unwrap();
    assert_eq!(fs.mkdir("/d"), Err(FsError::Exists));
    assert_eq!(fs.read("/d", 0, 1), Err(FsError::IsDir));
    assert_eq!(fs.unlink("/nothing"), Err(FsError::NotFound));
    assert_eq!(fs.create("/d/x/y"), Err(FsError::NotFound));
}

#[test]
fn rename_moves_a_whole_subtree() {
    let mut fs = small_fs();
    fs.mkdir("/a").unwrap();
    fs.mkdir("/a/b").unwrap();
    fs.create("/a/b/f").unwrap();
    fs.write("/a/b/f", 2 * BS as u64, b"deep").unwrap();
    fs.rename("/a", "/z").unwrap();
    assert_eq!(fs.read("/z/b/f", 2 * BS as u64, 4).unwrap(), b"deep");
    assert!(matches!(fs.stat("/a"), Err(FsError::NotFound)));
    let tree = fs.dump().unwrap();
    assert_eq!(
        tree.keys().collect::<Vec<_>>(),
        ["/", "/z", "/z/b", "/z/b/f"]
    );
}
