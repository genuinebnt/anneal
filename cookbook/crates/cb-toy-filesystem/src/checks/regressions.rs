//! Regressions: each of these failed before its fix.

use crate::block::{BS, Block, p32, p64, zero_block};
use crate::checks::generate::new_mem_fs;
use crate::device::{BlockDevice, MemDisk};
use crate::dir::{encode_entry, parse_dir};
use crate::errors::{FsError, R};
use crate::fault::{CrashMode, FaultDevice};
use crate::fs::Fs;

use crate::layout::{Geometry, JMAGIC, MIN_JOURNAL, ND, PPB, ROOT};

/// A disk whose n-th write from now fails once; every other call works.
struct FlakyDisk {
    disk: MemDisk,
    fail_in: Option<u64>,
}
impl BlockDevice for FlakyDisk {
    fn num_blocks(&self) -> u64 {
        self.disk.num_blocks()
    }
    fn read_block(&mut self, n: u64, buf: &mut Block) -> R<()> {
        self.disk.read_block(n, buf)
    }
    fn write_block(&mut self, n: u64, buf: &Block) -> R<()> {
        match self.fail_in {
            Some(0) => {
                self.fail_in = None;
                Err(FsError::Io("injected".into()))
            }
            other => {
                self.fail_in = other.map(|k| k - 1);
                self.disk.write_block(n, buf)
            }
        }
    }
    fn sync(&mut self) -> R<()> {
        self.disk.sync()
    }
}

fn two_files() -> Fs<MemDisk> {
    let mut fs = new_mem_fs(512, 64);
    fs.mkdir("/d").unwrap();
    fs.create("/d/f").unwrap();
    fs.write("/d/f", 0, &[7; 5000]).unwrap();
    fs
}

/// Blocks the data bitmap marks as used.
pub(crate) fn used_blocks<D: BlockDevice>(fs: &mut Fs<D>) -> u64 {
    fs.sb.total_blocks - fs.free_blocks().unwrap()
}

/// Fourteen regressions: each of these failed before its fix.
pub fn regression_tests() {
    // 1. an inode whose bitmap bit was lost is still in use: repair must set the bit, not free the file's blocks
    let mut fs = two_files();
    let used = used_blocks(&mut fs);
    let f = fs.resolve("/d/f").unwrap();
    let ibm = fs.sb.ibm_start;
    fs.tx(|fs| fs.bit_put(ibm, f as u64, false)).unwrap();
    fs.fsck(true).unwrap();
    assert!(fs.fsck(false).unwrap().is_clean(), "lost inode bit");
    assert_eq!(fs.read("/d/f", 0, 5000).unwrap(), vec![7; 5000]);
    assert_eq!(used_blocks(&mut fs), used);

    // 2. a directory that cannot be read hides its children: repair must not free what it could not see
    let mut fs = two_files();
    let used = used_blocks(&mut fs);
    let (d, f) = (fs.resolve("/d").unwrap(), fs.resolve("/d/f").unwrap());
    let dir_block = fs.load_inode(d).unwrap().direct[0] as u64;
    fs.tx(|fs| {
        let mut b = fs.rd(dir_block)?;
        b[4] = 200; // the name length of the first entry
        fs.wr(dir_block, &b);
        Ok(())
    })
    .unwrap();
    let rep = fs.fsck(true).unwrap();
    assert!(!rep.is_clean());
    assert_eq!(
        used_blocks(&mut fs),
        used,
        "repair freed blocks it could not account for"
    );
    assert!(
        fs.bit_get(fs.sb.ibm_start, f as u64).unwrap(),
        "repair freed a hidden file"
    );
    assert_eq!(fs.load_inode(f).unwrap().size, 5000);

    // 3. a directory cycle: dump and rename answer with an error instead of looping
    let mut fs = new_mem_fs(512, 64);
    fs.mkdir("/a").unwrap();
    fs.mkdir("/a/b").unwrap();
    fs.mkdir("/x").unwrap();
    let (a, b) = (fs.resolve("/a").unwrap(), fs.resolve("/a/b").unwrap());
    fs.tx(|fs| fs.add_entry(b, "again", a)).unwrap();
    assert!(
        matches!(fs.dump(), Err(FsError::Corrupt(_))),
        "dump of a cycle"
    );
    fs.tx(|fs| fs.set_entry(b, "..", b)).unwrap();
    assert!(
        matches!(fs.rename("/x", "/a/b/x"), Err(FsError::Corrupt(_))),
        "'..' cycle"
    );

    // 4. a directory claiming gigabytes is refused before anything that size is allocated
    let mut fs = two_files();
    let d = fs.resolve("/d").unwrap();
    let mut i = fs.load_inode(d).unwrap();
    i.size = 1 << 31;
    fs.tx(|fs| fs.store_inode(d, &i)).unwrap();
    assert!(
        matches!(fs.readdir("/d"), Err(FsError::Corrupt(_))),
        "huge directory"
    );

    // 5. every journal that format accepts can format and take a large write across the indirect boundaries
    for journal_blocks in 4..=20 {
        let g = Geometry {
            total_blocks: 1600,
            inode_count: 32,
            journal_blocks,
        };
        match Fs::format(MemDisk::new(1600), &g) {
            Err(FsError::BadGeometry(_)) => assert!(journal_blocks < MIN_JOURNAL),
            Err(e) => panic!("journal of {journal_blocks}: {e}"),
            Ok(mut fs) => {
                fs.create("/big").unwrap();
                for off in [10 * BS as u64 + 1, (ND as u64 + PPB - 3) * BS as u64 + 7] {
                    fs.write("/big", off, &vec![5; 40 * BS])
                        .unwrap_or_else(|e| panic!("journal of {journal_blocks}: {e}"));
                }
            }
        }
    }

    // 6. after a commit that failed on the device, nothing more is served until the next mount
    let g = Geometry {
        total_blocks: 256,
        inode_count: 32,
        journal_blocks: 32,
    };
    for k in 0..14 {
        let dev = FlakyDisk {
            disk: MemDisk::new(256),
            fail_in: None,
        };
        let mut fs = Fs::format(dev, &g).unwrap();
        fs.cache.dev.fail_in = Some(k);
        if fs.create("/a").is_ok() {
            continue;
        }
        assert_eq!(fs.create("/b"), Err(FsError::Poisoned), "write {k}");
        assert_eq!(fs.readdir("/"), Err(FsError::Poisoned), "write {k}");
        let mut fs = Fs::mount(fs.into_device()).unwrap();
        assert!(fs.fsck(false).unwrap().is_clean(), "write {k}");
    }

    // 7. a journal header carrying the largest sequence number must not overflow the next commit
    let mut dev = two_files().into_device();
    let mut h = zero_block();
    p32(&mut h[..], 0, JMAGIC);
    p64(&mut h[..], 8, u64::MAX);
    dev.write_block(1, &h).unwrap();
    Fs::mount(dev).unwrap().create("/after").unwrap();

    // 8. a power cut during a re-format leaves either an error at mount or an empty, clean filesystem
    let g = Geometry {
        total_blocks: 128,
        inode_count: 32,
        journal_blocks: 16,
    };
    let old = {
        let mut fs = Fs::format(FaultDevice::new(128), &g).unwrap();
        fs.mkdir("/old").unwrap();
        fs.create("/old/f").unwrap();
        fs.cache.dev.snapshot()
    };
    for k in 0..60 {
        for seed in 0..40 {
            let mut dev = FaultDevice::from_image(old.clone());
            dev.arm(Some(k));
            // format takes the device by value, so lend it through a handle that keeps it
            let result = Fs::format(&mut dev, &g).map(|_| ());
            if result.is_ok() {
                continue;
            }
            let img = dev.post_crash_image(CrashMode::Chaos(seed));
            if img == old {
                continue; // nothing reached the disk
            }
            if let Ok(mut fs) = Fs::mount(MemDisk::from_image(img)) {
                let tree = fs.dump().unwrap();
                let rep = fs.fsck(false).unwrap();
                assert!(
                    (tree.len() == 1 || tree.len() == 3) && rep.is_clean(),
                    "re-format cut after {k} writes (seed {seed}): {:?}",
                    rep.problems
                );
            }
        }
    }

    // 9. two entries with one name are reported
    let mut fs = two_files();
    let d = fs.resolve("/d").unwrap();
    let f = fs.resolve("/d/f").unwrap();
    fs.tx(|fs| {
        fs.adjust_nlink(f, 1)?;
        fs.add_entry(d, "f", f)
    })
    .unwrap();
    assert!(
        fs.fsck(false)
            .unwrap()
            .problems
            .iter()
            .any(|p| p.contains("twice"))
    );

    // 10. writing a file's data changes its change time too
    let mut fs = two_files();
    let before = fs.stat("/d/f").unwrap().ctime;
    fs.write("/d/f", 0, b"x").unwrap();
    assert!(fs.stat("/d/f").unwrap().ctime > before);

    // 11. pointer blocks that name each other cannot make a file own more blocks than the disk has
    let mut fs = two_files();
    let f = fs.resolve("/d/f").unwrap();
    let mut i = fs.load_inode(f).unwrap();
    let (x, y) = (500u32, 501u32);
    i.dind = x;
    fs.tx(|fs| {
        for (block, target) in [(x, y), (y, 502)] {
            let mut b = zero_block();
            for at in 0..PPB as usize {
                p32(&mut b[..], at * 4, target);
            }
            fs.wr(block as u64, &b);
        }
        fs.store_inode(f, &i)
    })
    .unwrap();
    assert!(
        matches!(fs.stat("/d/f"), Err(FsError::Corrupt(_))),
        "a tree bigger than the disk"
    );

    // 14. repair fits a small journal even when each fix dirties two blocks (freeing an inode: its table block and the bitmap)
    let g = Geometry {
        total_blocks: 600,
        inode_count: 520,
        journal_blocks: MIN_JOURNAL,
    };
    let mut fs = Fs::format(MemDisk::new(600), &g).unwrap();
    for i in 0..500 {
        fs.create(&format!("/{i}")).unwrap();
    }
    // sixteen orphans in sixteen different inode table blocks
    for i in (0..500).step_by(32) {
        fs.tx(|fs| fs.remove_entry(ROOT, &i.to_string())).unwrap();
    }
    assert_eq!(
        fs.fsck(true).map(|r| r.fixed),
        Ok(16),
        "repair of many orphans"
    );
    assert!(fs.fsck(false).unwrap().is_clean());

    // 13. a cut can fall on a sync, while every write before it is still in doubt
    let mut dev = FaultDevice::new(4);
    dev.arm(Some(1));
    dev.write_block(1, &[1; BS]).unwrap();
    assert_eq!(
        dev.sync(),
        Err(FsError::Crashed),
        "the sync after the last allowed write"
    );
    assert_eq!(dev.pending.len(), 1);

    // 12. a stored name with a slash is damage, and a block number near the end of u64 is only out of range
    assert!(parse_dir(&encode_entry(3, "a/b")).is_err());
    let mut buf = zero_block();
    assert!(MemDisk::new(2).read_block((1 << 52) - 1, &mut buf).is_err());
}
