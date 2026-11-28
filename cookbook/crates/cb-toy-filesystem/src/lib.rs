//! CAPSTONE 11 (storage): a toy UNIX filesystem on a block device: inodes, indirect blocks, directories, a write-ahead journal, fsck, and a buffer cache.
//! LEVEL: capstone
//! Use in: understanding ext2/ext3/ext4 and xv6-style filesystems, embedded storage engines, crash-consistency testing of any on-disk format.   Run: cargo run --release -p cb-toy-filesystem
#![allow(dead_code)]
//!
//! WHAT: a filesystem stored in ONE file that is treated as an array of 4096-byte blocks (a BLOCK DEVICE). Everything above the device
//! (cache, journal, allocators, inodes, directories, path resolution) is ordinary Rust over `read_block / write_block / sync`.
//!
//! ON-DISK LAYOUT (block numbers; the example geometry is 256 blocks, 64 inodes, 64 journal blocks):
//!
//! ```text
//!   0        1 .. 1+J          ibm        dbm .. dbm+D        itable ..            data_start .. total
//!  +--------+-----------------+----------+-------------------+--------------------+--------------------+
//!  | super  | journal         | inode    | data-block bitmap | inode table        | data blocks        |
//!  | block  | hdr|images..|cmt| bitmap   | (1 bit per block)  | (32 x 128 B/block) | files, dirs, ind.  |
//!  +--------+-----------------+----------+-------------------+--------------------+--------------------+
//!   magic, version, geometry, crc32        bit i = block i (metadata bits pre-set; next-fit allocator)
//!
//!   inode (128 B): kind, nlink, mode, size, mtime, ctime, direct[12], single-indirect, double-indirect
//!   file blocks: 12 direct + 1024 (via indirect) + 1024*1024 (via double indirect) = 1,049,612 blocks  (about 4.0 GiB)
//!   directory  : a regular file whose content is 64-byte entries [inode u32][name_len u8][name <= 59 B]; "." and ".." are real entries
//! ```
//!
//! JOURNAL (ext3 `data=journal` style, one transaction at a time): every public operation is a TRANSACTION, except that a long write is
//! cut into several (each is atomic, the whole write is not: after a crash or NoSpace a prefix of it may be there). Block writes only go to the
//! buffer cache (dirty, never evicted). COMMIT = write [header: seq, target block numbers] + [block images], sync, write [commit record:
//! seq + crc32 over header and images], sync, then CHECKPOINT the images to their home locations, sync, and finally mark the journal clean.
//! Recovery on mount: a header with a matching, checksummed commit record is replayed (idempotent: the same images are written again);
//! anything else is discarded. So a crash at any write boundary leaves the operation either entirely applied or not applied at all.
//! The checksum is what makes torn and REORDERED writes between two syncs harmless (the fault injector below simulates both).
//!
//! FSCK walks the tree from the root and checks: every entry points at an allocated inode, link counts equal the number of directory
//! entries, no block is claimed twice (cross-link), bitmaps equal the set of reachable blocks, no orphan inodes, "." and ".." are right,
//! every directory is reachable exactly once, no name is there twice. Simple problems (link counts, leaked blocks, orphans, missing bits)
//! are repaired. If some part of the tree cannot be read, repair only marks things used: it frees nothing it could not account for.
//!
//! REPAIR CAN FREE LIVE DATA: a directory whose size was shortened, or an entry that was zeroed, looks like fewer names. The walk seems
//! complete, so the files named there are taken for orphans and freed.
//!
//! WHAT THE CRASH TESTS CANNOT PROVE: with a checksummed commit record, no cut shows a need for the sync between the journal copies and
//! that record; nor for the last sync of a commit, of recovery or of format. Removing any other sync of these three makes a check fail.
//!
//! LIMITS: only the superblock and journal records are checksummed, so some damage elsewhere cannot be told from good data (a directory
//! whose kind byte says "file" hides its children, and repair would free them). Timestamps come from a counter that restarts at each
//! mount. A very large device with a small journal can make one unlink too big for a transaction.
//!
//! COMMON USES: ext2 taught the inode/indirect-block/bitmap design (that is this file's layout); ext3/ext4 added the journal (crash recovery
//! in time proportional to the log, not the disk, and the checksummed commit block of ext4's journal_checksum); FFS introduced cylinder
//! groups and locality-aware allocation (here: next-fit); xv6's file system (a few hundred lines in C) is the smallest teaching
//! implementation of inodes + log + directories; ZFS-style designs put checksums on everything and detect silent corruption (here: the
//! superblock and journal records are checksummed). The same crash-injection method tests databases and key-value stores.
//! Read: https://pages.cs.wisc.edu/~remzi/OSTEP/file-implementation.pdf , https://pdos.csail.mit.edu/6.828/2023/xv6/book-riscv-rev3.pdf

// Read the modules from the bottom of the stack up: errors and block (the shared basics), device and fault (the disks),
// cache, layout (what the bytes on disk mean), then the filesystem itself: fs (the handle, format and mount), journal,
// alloc, bmap, dir, ops (the public operations) and fsck. `Fs` is one struct; each of those modules adds one `impl`
// block to it.
mod alloc; // block access, the bitmaps (next-fit) and the inode table
mod block; // the 4096-byte block, little-endian fields, CRC-32
mod bmap; // the file block map (direct, indirect, double indirect) and file data
mod cache; // the LRU write-back buffer cache (no-steal)
mod device; // the block device trait, a real file and a memory disk
mod dir; // directories of 64-byte entries and path resolution
mod errors; // FsError
mod fault; // the crash-injecting device the tests use
mod fs; // the Fs handle: format and mount
mod fsck; // the consistency check and its repairs
mod journal; // transactions, commit and recovery
mod layout; // the superblock, the inode and the geometry
mod ops; // create, mkdir, write, read, truncate, unlink, rmdir, link, rename, stat, readdir

pub mod checks;

pub use block::{BS, Block};
pub use device::{BlockDevice, FileDevice, MemDisk};
pub use errors::FsError;
pub use fs::{Clock, Fs, Kind, Node, Stat};
pub use fsck::FsckReport;
pub use layout::{DIRENT, Geometry, INODE_SIZE, MAX_BLOCKS, MAX_FILE_SIZE};
