//! Damaged and real disks: fsck finds and repairs planted damage, garbage images never panic, and a filesystem
//! on a real file survives unmount and mount.

use std::path::PathBuf;

use crate::block::BS;
use crate::checks::generate::new_mem_fs;
use crate::device::{FileDevice, MemDisk};
use crate::errors::FsError;
use crate::fault::Rng;
use crate::fs::Fs;
use crate::layout::{Geometry, K_FILE};

/// fsck detects planted damage and repairs the simple problems. Returns how many fixes the repair made.
pub fn fsck_test() -> usize {
    let mut fs = new_mem_fs(512, 64);
    fs.mkdir("/d").unwrap();
    for i in 0..4 {
        fs.create(&format!("/d/f{i}")).unwrap();
        fs.write(&format!("/d/f{i}"), 0, &vec![i as u8 + 1; 5000])
            .unwrap();
    }
    assert!(fs.fsck(false).unwrap().is_clean());
    let v0 = fs.resolve("/d/f0").unwrap();
    let victim = fs.load_inode(v0).unwrap();
    let b0 = victim.direct[0] as u64;
    let sb = fs.sb;
    fs.tx(|fs| {
        fs.bit_put(sb.dbm_start, b0, false)?; // in-use block marked free
        fs.bit_put(sb.dbm_start, sb.total_blocks - 1, true)?; // leaked block
        fs.alloc_inode(K_FILE, 1)?; // orphan inode
        let ino = fs.resolve("/d/f1")?;
        let mut i = fs.load_inode(ino)?;
        i.nlink = 7; // wrong link count
        fs.store_inode(ino, &i)?;
        Ok(())
    })
    .unwrap();
    let rep = fs.fsck(false).unwrap();
    assert!(rep.problems.len() >= 4, "found {:?}", rep.problems);
    let joined = rep.problems.join("|");
    for needle in ["marked free", "leak", "orphan inode", "link count"] {
        assert!(joined.contains(needle), "missing '{needle}' in {joined}");
    }
    let fixed = fs.fsck(true).unwrap().fixed;
    assert!(fixed >= 4);
    assert!(fs.fsck(false).unwrap().is_clean(), "repair converges");
    // a cross-linked block is detected (not auto-repaired)
    let a = fs.resolve("/d/f2").unwrap();
    let bnum = fs.resolve("/d/f3").unwrap();
    let ia = fs.load_inode(a).unwrap();
    let mut ib = fs.load_inode(bnum).unwrap();
    ib.direct[0] = ia.direct[0];
    fs.tx(|fs| fs.store_inode(bnum, &ib)).unwrap();
    let rep = fs.fsck(false).unwrap();
    assert!(
        rep.problems.iter().any(|p| p.contains("cross-linked")),
        "{:?}",
        rep.problems
    );
    fixed
}

/// Garbage images never panic. Returns how many of the 300 randomly corrupted images still mounted.
pub fn garbage_test() -> usize {
    let mut rng = Rng::new(99);
    assert!(Fs::mount(MemDisk::new(0)).is_err());
    assert_eq!(Fs::mount(MemDisk::new(300)).err(), Some(FsError::BadMagic));
    let junk: Vec<u8> = (0..300 * BS).map(|_| rng.next() as u8).collect();
    assert_eq!(
        Fs::mount(MemDisk::from_image(junk)).err(),
        Some(FsError::BadMagic)
    );
    let good = {
        let mut fs = new_mem_fs(300, 32);
        fs.mkdir("/x").unwrap();
        fs.create("/x/y").unwrap();
        fs.write("/x/y", 0, &vec![3u8; 9000]).unwrap();
        fs.into_device().data
    };
    let mut bad = good.clone();
    bad[20] ^= 1; // geometry byte flipped: checksum no longer matches
    assert_eq!(
        Fs::mount(MemDisk::from_image(bad)).err(),
        Some(FsError::BadChecksum)
    );
    assert!(matches!(
        Fs::mount(MemDisk::from_image(good[..100 * BS].to_vec())).err(),
        Some(FsError::BadGeometry(_))
    ));
    // random corruption anywhere after the superblock: mount/fsck/dump may fail with errors, but must never panic
    let mut mounted = 0;
    for i in 0..300u64 {
        let mut img = good.clone();
        for _ in 0..1 + i % 6 {
            let blk = 1 + rng.below(299) as usize;
            let region = if rng.chance(70) {
                rng.below(160) as usize
            } else {
                rng.below(BS as u64) as usize
            };
            img[blk * BS + region % BS] = rng.next() as u8;
        }
        if let Ok(mut fs) = Fs::mount(MemDisk::from_image(img)) {
            mounted += 1;
            let _ = fs.fsck(false);
            let _ = fs.dump();
            let _ = fs.write("/x/y", 100, b"hi");
            let _ = fs.unlink("/x/y");
            let _ = fs.rmdir("/x");
        }
    }
    mounted
}

/// A file that is removed when this value is dropped.
struct TempFile(PathBuf);
impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
/// A filesystem on a real file survives unmount and mount. Returns the size of the big file and the image's file name.
pub fn persistence_test() -> (usize, String) {
    let tmp = TempFile(std::env::temp_dir().join(format!("c11_toyfs_{}.img", std::process::id())));
    let geo = Geometry {
        total_blocks: 1024,
        inode_count: 128,
        journal_blocks: 64,
    };
    let big: Vec<u8> = (0..150_000u32).map(|i| (i * 31 % 251) as u8).collect();
    {
        let mut fs = Fs::format(FileDevice::create(&tmp.0, 1024).unwrap(), &geo).unwrap();
        fs.mkdir("/docs").unwrap();
        fs.create("/docs/big.bin").unwrap();
        fs.write("/docs/big.bin", 0, &big).unwrap();
        fs.create("/docs/sparse").unwrap();
        fs.write("/docs/sparse", 5_000_000, b"tail").unwrap(); // lands in the double-indirect area
        fs.link("/docs/big.bin", "/alias").unwrap();
    } // dropped = unmounted
    let mut fs = Fs::mount(FileDevice::open(&tmp.0).unwrap()).unwrap();
    assert_eq!(fs.read("/alias", 0, 200_000).unwrap(), big);
    assert_eq!(fs.stat("/alias").unwrap().nlink, 2);
    assert_eq!(fs.read("/docs/sparse", 5_000_000, 10).unwrap(), b"tail");
    assert_eq!(fs.stat("/docs/sparse").unwrap().size, 5_000_004);
    assert!(fs.fsck(false).unwrap().is_clean());
    (
        big.len(),
        tmp.0.file_name().unwrap().to_string_lossy().into_owned(),
    )
}
