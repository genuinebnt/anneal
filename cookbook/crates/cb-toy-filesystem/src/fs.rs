//! The filesystem handle: the `Fs` struct, `format` and `mount`, and the plain types the operations return.
//! The rest of `Fs` is spread over the next modules, one `impl` block each: the journal, the allocators, the
//! block map, directories, the public operations and fsck.

use crate::block::{p32, zero_block};
use crate::cache::Cache;
use crate::device::BlockDevice;
use crate::errors::{FsError, R};
use crate::layout::{BITS, Geometry, JMAGIC, K_DIR, ROOT, Super};

/// Where timestamps come from. The default is a counter, so runs are deterministic.
pub trait Clock {
    fn now(&mut self) -> u64;
}
/// deterministic injected clock: every call is one tick
struct TickClock(u64);
impl Clock for TickClock {
    fn now(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

/// A file or a directory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    File,
    Dir,
}
/// What `stat` returns.
#[derive(Clone, Debug)]
pub struct Stat {
    pub ino: u32,
    pub kind: Kind,
    pub size: u64,
    pub nlink: u16,
    pub blocks: usize,
    pub mtime: u64,
    pub ctime: u64,
}
/// One entry of a `dump`.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub kind: Kind,
    pub data: Vec<u8>,
    pub nlink: u16,
}

#[derive(Default, Clone, Debug)]
pub(crate) struct FsStats {
    pub(crate) commits: u64,
    pub(crate) journal_images: u64,
    pub(crate) replayed: u64,
}

/// A mounted filesystem on the device `D`.
pub struct Fs<D: BlockDevice> {
    pub(crate) cache: Cache<D>,
    pub(crate) sb: Super,
    pub(crate) clock: Box<dyn Clock>,
    pub(crate) jseq: u64,
    pub(crate) now: u64,
    pub(crate) in_tx: bool,
    pub(crate) poisoned: bool,
    pub(crate) ino_cursor: u64,
    pub(crate) blk_cursor: u64,
    pub(crate) stats: FsStats,
}

impl<D: BlockDevice> Fs<D> {
    /// Writes an empty filesystem with geometry `g` to `dev` and mounts it.
    pub fn format(mut dev: D, g: &Geometry) -> R<Fs<D>> {
        let sb = Super::layout(g)?;
        if dev.num_blocks() < sb.total_blocks {
            return Err(FsError::BadGeometry(
                "device smaller than the requested filesystem".into(),
            ));
        }
        let z = zero_block();
        // Take the old superblock away first, and make that durable. From here until the new one is written, nothing mounts:
        // a half-made filesystem can never be read with the old one's journal or bitmaps.
        dev.write_block(0, &z)?;
        dev.sync()?;
        for n in 1..sb.data_start {
            dev.write_block(n, &z)?;
        }
        let mut jh = zero_block();
        p32(&mut jh[..], 0, JMAGIC);
        dev.write_block(sb.journal_start, &jh)?;
        let mut ibm = zero_block();
        ibm[0] |= 1; // inode 0 is never valid
        dev.write_block(sb.ibm_start, &ibm)?;
        let dbm_blocks = sb.itable_start - sb.dbm_start;
        for bi in 0..dbm_blocks {
            let mut b = zero_block();
            for bit in (bi * BITS)..((bi + 1) * BITS).min(sb.data_start) {
                b[((bit % BITS) / 8) as usize] |= 1 << (bit % 8);
            }
            dev.write_block(sb.dbm_start + bi, &b)?;
        }
        dev.sync()?;
        dev.write_block(0, &sb.encode())?;
        dev.sync()?;
        let mut fs = Fs::mount_inner(dev, Box::new(TickClock(0)), false)?;
        fs.tx(|fs| {
            let ino = fs.alloc_inode(K_DIR, 2)?;
            assert_eq!(ino, ROOT);
            fs.init_dir(ino, ino)
        })?;
        Ok(fs)
    }

    /// Mounts the filesystem on `dev`, replaying the journal if a committed transaction is there.
    pub fn mount(dev: D) -> R<Fs<D>> {
        Fs::mount_with_clock(dev, Box::new(TickClock(0)))
    }

    /// Mounts like [`Fs::mount`], with `clock` for the timestamps.
    pub fn mount_with_clock(dev: D, clock: Box<dyn Clock>) -> R<Fs<D>> {
        Fs::mount_inner(dev, clock, true)
    }

    fn mount_inner(mut dev: D, clock: Box<dyn Clock>, check_root: bool) -> R<Fs<D>> {
        let (sb, seq, replayed) = Fs::replay_journal(&mut dev)?;
        let mut fs = Fs {
            cache: Cache::new(dev, 128),
            sb,
            clock,
            jseq: seq,
            now: 0,
            in_tx: false,
            poisoned: false,
            ino_cursor: 1,
            blk_cursor: sb.data_start,
            stats: FsStats {
                replayed,
                ..Default::default()
            },
        };
        if !check_root {
            return Ok(fs);
        }
        let root = fs.load_inode(ROOT)?;
        if root.kind != K_DIR || !fs.bit_get(sb.ibm_start, ROOT as u64)? {
            return Err(FsError::Corrupt("root inode is not a directory".into()));
        }
        Ok(fs)
    }

    /// Unmounts and hands back the device. Every operation has already committed, so nothing is lost.
    pub fn into_device(self) -> D {
        self.cache.dev
    }
}
