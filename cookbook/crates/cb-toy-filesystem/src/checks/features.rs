//! Hand-written checks: paths, links, rename, sparse files, truncate, typed errors and the clock; the size limits
//! at the indirect boundaries; and a full device (ENOSPC).

use crate::block::BS;
use crate::checks::generate::new_mem_fs;
use crate::errors::FsError;
use crate::layout::{MAX_BLOCKS, MAX_FILE_SIZE, ROOT};

/// Paths, "." and "..", links, rename, sparse files, truncate, typed errors and the clock.
pub fn feature_tests() {
    let mut fs = new_mem_fs(1024, 128);
    // paths, ".", "..", readdir, nlink
    fs.mkdir("/usr").unwrap();
    fs.mkdir("/usr/lib").unwrap();
    fs.create("/usr/lib/libc.so").unwrap();
    fs.write("/usr/lib/libc.so", 0, b"hello libc").unwrap();
    assert_eq!(
        fs.read("/usr/lib/../lib/./libc.so", 0, 100).unwrap(),
        b"hello libc"
    );
    assert_eq!(
        fs.resolve("/usr/lib/..").unwrap(),
        fs.resolve("/usr").unwrap()
    );
    assert_eq!(fs.resolve("/..").unwrap(), ROOT, "root's parent is root");
    assert_eq!(fs.stat("/usr").unwrap().nlink, 3); // entry in /, own ".", and lib's ".."
    assert_eq!(fs.stat("/").unwrap().nlink, 3);
    assert_eq!(
        fs.readdir("/usr")
            .unwrap()
            .iter()
            .map(|e| e.0.as_str())
            .collect::<Vec<_>>(),
        vec!["lib"]
    );
    // typed errors
    assert_eq!(fs.create("/usr/lib/libc.so"), Err(FsError::Exists));
    assert_eq!(fs.create("/nope/x"), Err(FsError::NotFound));
    assert_eq!(fs.create("/usr/lib/libc.so/x"), Err(FsError::NotDir));
    assert_eq!(fs.rmdir("/usr"), Err(FsError::NotEmpty));
    assert_eq!(fs.unlink("/usr"), Err(FsError::IsDir));
    assert_eq!(fs.rmdir("/usr/lib/libc.so"), Err(FsError::NotDir));
    assert_eq!(
        fs.create(&format!("/{}", "x".repeat(60))),
        Err(FsError::NameTooLong)
    );
    assert_eq!(
        fs.create("relative"),
        Err(FsError::Invalid("path must be absolute"))
    );
    assert_eq!(
        fs.rename("/usr", "/usr/lib/inner"),
        Err(FsError::Invalid("cannot move a directory into itself"))
    );
    assert_eq!(fs.link("/usr", "/u2"), Err(FsError::IsDir));
    // hard links
    fs.link("/usr/lib/libc.so", "/libc-link").unwrap();
    assert_eq!(fs.stat("/libc-link").unwrap().nlink, 2);
    assert_eq!(
        fs.stat("/libc-link").unwrap().ino,
        fs.stat("/usr/lib/libc.so").unwrap().ino
    );
    fs.write("/libc-link", 5, b"LIBC").unwrap();
    assert_eq!(fs.read("/usr/lib/libc.so", 0, 100).unwrap(), b"helloLIBCc");
    let free_before = fs.free_blocks().unwrap();
    fs.unlink("/usr/lib/libc.so").unwrap();
    assert_eq!(fs.stat("/libc-link").unwrap().nlink, 1);
    assert_eq!(
        fs.free_blocks().unwrap(),
        free_before,
        "data survives while a link remains"
    );
    fs.unlink("/libc-link").unwrap();
    assert_eq!(
        fs.free_blocks().unwrap(),
        free_before + 1,
        "last unlink frees the block"
    );
    // rename directory across parents fixes ".." and link counts
    fs.mkdir("/other").unwrap();
    fs.rename("/usr/lib", "/other/lib").unwrap();
    assert_eq!(
        fs.resolve("/other/lib/..").unwrap(),
        fs.resolve("/other").unwrap()
    );
    assert_eq!(
        (
            fs.stat("/usr").unwrap().nlink,
            fs.stat("/other").unwrap().nlink
        ),
        (2, 3)
    );
    fs.rmdir("/other/lib").unwrap();
    fs.rmdir("/other").unwrap();
    fs.rmdir("/usr").unwrap();
    // sparse file: hole reads as zeros without allocating
    fs.create("/sparse").unwrap();
    fs.write("/sparse", 10 * BS as u64 + 5, b"X").unwrap();
    let s = fs.stat("/sparse").unwrap();
    assert_eq!((s.size, s.blocks), (10 * BS as u64 + 6, 1));
    assert!(
        fs.read("/sparse", 0, 10 * BS)
            .unwrap()
            .iter()
            .all(|b| *b == 0)
    );
    assert_eq!(
        fs.stat("/sparse").unwrap().blocks,
        1,
        "reading holes allocates nothing"
    );
    // truncate shrink then grow reads zeros (tail of the kept block was cleared)
    fs.create("/t").unwrap();
    fs.write("/t", 0, &vec![0xAB; 6000]).unwrap();
    fs.truncate("/t", 100).unwrap();
    fs.truncate("/t", 6000).unwrap();
    let t = fs.read("/t", 0, 6000).unwrap();
    assert!(t[..100].iter().all(|b| *b == 0xAB) && t[100..].iter().all(|b| *b == 0));
    assert_eq!(fs.stat("/t").unwrap().blocks, 1);
    // timestamps come from the injected clock and move forward
    let (m1, c1) = (fs.stat("/t").unwrap().mtime, fs.stat("/t").unwrap().ctime);
    fs.write("/t", 0, b"z").unwrap();
    assert!(fs.stat("/t").unwrap().mtime > m1 && fs.stat("/t").unwrap().ctime > c1);
    // overwrite in the middle of a block (read-modify-write) keeps neighbours
    fs.write("/t", 4090, &[7u8; 12]).unwrap();
    let t = fs.read("/t", 4088, 16).unwrap();
    assert_eq!(&t[..2], &[0, 0]);
    assert_eq!(&t[2..14], &[7u8; 12]);
    assert!(fs.fsck(false).unwrap().is_clean());
}

/// Size limits at the direct, indirect and double-indirect boundaries.
pub fn limits_test() {
    assert_eq!(MAX_BLOCKS, 12 + 1024 + 1024 * 1024);
    assert_eq!(MAX_FILE_SIZE, 4_299_210_752);
    let mut fs = new_mem_fs(512, 32);
    let base = fs.free_blocks().unwrap();
    fs.create("/big").unwrap();
    // first byte of each region: last direct, first indirect, last indirect, first double-indirect
    for (lbn, expect_blocks) in [(11u64, 1usize), (12, 3), (12 + 1023, 3), (12 + 1024, 6)] {
        let off = lbn * BS as u64 + 17;
        fs.write("/big", off, &[lbn as u8 | 0x80; 3]).unwrap();
        assert_eq!(fs.read("/big", off, 3).unwrap(), vec![lbn as u8 | 0x80; 3]);
        let b = fs.stat("/big").unwrap().blocks;
        assert!(b >= expect_blocks - 1, "lbn {lbn}: {b} blocks");
    }
    // the very last byte a file may hold
    fs.write("/big", MAX_FILE_SIZE - 1, &[0x5A]).unwrap();
    assert_eq!(fs.read("/big", MAX_FILE_SIZE - 1, 10).unwrap(), vec![0x5A]);
    assert_eq!(fs.stat("/big").unwrap().size, MAX_FILE_SIZE);
    assert_eq!(
        fs.write("/big", MAX_FILE_SIZE, &[1]),
        Err(FsError::FileTooBig)
    );
    assert_eq!(
        fs.write("/big", MAX_FILE_SIZE - 1, &[1, 2]),
        Err(FsError::FileTooBig)
    );
    assert_eq!(
        fs.truncate("/big", MAX_FILE_SIZE + 1),
        Err(FsError::FileTooBig)
    );
    assert_eq!(
        fs.read("/big", 0, 3).unwrap(),
        vec![0, 0, 0],
        "holes in between"
    );
    assert!(fs.fsck(false).unwrap().is_clean());
    // shrinking into the double-indirect area frees the tail, truncating to 0 frees everything
    fs.truncate("/big", (12 + 1024 + 5) * BS as u64).unwrap();
    assert!(fs.fsck(false).unwrap().is_clean());
    assert_eq!(
        fs.read("/big", (12 + 1024) as u64 * BS as u64 + 17, 3)
            .unwrap(),
        vec![(12 + 1024) as u8 | 0x80; 3]
    );
    fs.truncate("/big", 0).unwrap();
    fs.unlink("/big").unwrap();
    assert_eq!(
        fs.free_blocks().unwrap(),
        base,
        "every direct, indirect and double-indirect block returned"
    );
    assert!(fs.fsck(false).unwrap().is_clean());
}

/// A full device (ENOSPC). Returns how many files filled it and the error that stopped the next one.
pub fn enospc_test() -> (usize, FsError) {
    let mut fs = new_mem_fs(160, 40);
    let free0 = fs.free_blocks().unwrap();
    let mut made = Vec::new();
    let err = loop {
        let p = format!("/f{}", made.len());
        if let Err(e) = fs.create(&p) {
            break e;
        }
        made.push(p.clone());
        if let Err(e) = fs.write(&p, 0, &vec![0xEE; 3 * BS]) {
            break e;
        }
    };
    assert_eq!(err, FsError::NoSpace, "typed error");
    let rep = fs.fsck(false).unwrap();
    assert!(rep.is_clean(), "fsck after ENOSPC: {:?}", rep.problems);
    // a failed write leaves no partial garbage in the failing file and everything written earlier reads back
    for p in &made[..made.len().saturating_sub(1)] {
        assert_eq!(fs.read(p, 0, 3 * BS).unwrap(), vec![0xEE; 3 * BS]);
    }
    // a huge write on a full device fails with NoSpace and is rolled back (single transaction)
    fs.create("/extra").ok();
    let r = fs.write("/extra", 0, &vec![1u8; 15 * BS]);
    assert!(matches!(r, Err(FsError::NoSpace) | Err(FsError::NotFound)));
    assert!(fs.fsck(false).unwrap().is_clean());
    // free space again: it works
    for p in &made {
        fs.unlink(p).unwrap();
    }
    fs.unlink("/extra").ok();
    assert_eq!(fs.free_blocks().unwrap(), free0);
    fs.create("/again").unwrap();
    fs.write("/again", 0, &vec![9u8; 10 * BS]).unwrap();
    assert!(fs.fsck(false).unwrap().is_clean());
    // inode exhaustion is a different typed error
    let mut ifs = new_mem_fs(400, 8);
    let e = (0..)
        .map(|i| ifs.create(&format!("/n{i}")))
        .find_map(|r| r.err())
        .unwrap();
    assert_eq!(e, FsError::NoInodes);
    assert!(ifs.fsck(false).unwrap().is_clean());
    (made.len(), err)
}
