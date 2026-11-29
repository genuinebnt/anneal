//! The on-disk layout: the constants, the geometry, the superblock (with its checksum) and the 128-byte inode.

use crate::block::{BS, Block, crc32, g16, g32, g64, p16, p32, p64, zero_block};
use crate::errors::{FsError, R};

const MAGIC: u64 = 0x5459_4F46_5330_3031; // "TYOFS001"
const VERSION: u32 = 1;
pub(crate) const ND: usize = 12; // direct pointers
pub(crate) const PPB: u64 = (BS / 4) as u64; // pointers per indirect block = 1024
/// Blocks one file can hold: 12 direct, 1024 through the indirect block, 1024 * 1024 through the double-indirect one.
pub const MAX_BLOCKS: u64 = ND as u64 + PPB + PPB * PPB;
/// The largest file size in bytes (about 4.0 GiB).
pub const MAX_FILE_SIZE: u64 = MAX_BLOCKS * BS as u64;
/// Bytes per inode in the inode table.
pub const INODE_SIZE: usize = 128;
pub(crate) const INODES_PER_BLOCK: u64 = (BS / INODE_SIZE) as u64;
pub(crate) const BITS: u64 = (BS * 8) as u64;
/// Bytes per directory entry.
pub const DIRENT: usize = 64;
pub(crate) const MAX_NAME: usize = DIRENT - 5;
pub(crate) const ROOT: u32 = 1;
pub(crate) const K_FREE: u8 = 0;
pub(crate) const K_FILE: u8 = 1;
pub(crate) const K_DIR: u8 = 2;
pub(crate) const CHUNK_BLOCKS: u64 = 16; // one transaction writes into at most this many data blocks of a file
/// A transaction may also hold pointer blocks, bitmap blocks and an inode block: this many beside the data.
pub(crate) const TX_OVERHEAD: u64 = 8;
pub(crate) const MIN_JOURNAL: u32 = TX_OVERHEAD as u32 + 4; // header + commit record + overhead + two data blocks

// ----- journal record layout (inside the journal region) -----
pub(crate) const JMAGIC: u32 = 0x4A52_4E4C;
pub(crate) const CMAGIC: u32 = 0x434D_4954;

/// What `format` is asked for: the device size, the inode count and the journal size, in blocks.
#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub total_blocks: u64,
    pub inode_count: u32,
    pub journal_blocks: u32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Super {
    pub(crate) total_blocks: u64,
    pub(crate) inode_count: u32,
    pub(crate) journal_blocks: u32,
    pub(crate) journal_start: u64,
    pub(crate) ibm_start: u64,
    pub(crate) dbm_start: u64,
    pub(crate) itable_start: u64,
    pub(crate) data_start: u64,
}
impl Super {
    pub(crate) fn layout(g: &Geometry) -> R<Super> {
        if g.inode_count == 0 || g.inode_count as u64 + 1 > BITS {
            return Err(FsError::BadGeometry("inode count must be 1..32767".into()));
        }
        if g.journal_blocks < MIN_JOURNAL || g.journal_blocks > 1000 {
            return Err(FsError::BadGeometry(
                "journal must be 12..1000 blocks".into(),
            ));
        }
        let journal_start = 1;
        let ibm_start = journal_start + g.journal_blocks as u64;
        let dbm_start = ibm_start + 1;
        let dbm_blocks = g.total_blocks.div_ceil(BITS).max(1);
        let itable_start = dbm_start + dbm_blocks;
        let itable_blocks = (g.inode_count as u64 + 1).div_ceil(INODES_PER_BLOCK);
        let data_start = itable_start + itable_blocks;
        if g.total_blocks < data_start + 8 || g.total_blocks > u32::MAX as u64 {
            return Err(FsError::BadGeometry(format!(
                "device too small: {} blocks, metadata needs {}",
                g.total_blocks,
                data_start + 8
            )));
        }
        Ok(Super {
            total_blocks: g.total_blocks,
            inode_count: g.inode_count,
            journal_blocks: g.journal_blocks,
            journal_start,
            ibm_start,
            dbm_start,
            itable_start,
            data_start,
        })
    }
    pub(crate) fn encode(&self) -> Box<Block> {
        let mut b = zero_block();
        p64(&mut b[..], 0, MAGIC);
        p32(&mut b[..], 8, VERSION);
        p32(&mut b[..], 12, BS as u32);
        p64(&mut b[..], 16, self.total_blocks);
        p32(&mut b[..], 24, self.inode_count);
        p32(&mut b[..], 28, self.journal_blocks);
        p64(&mut b[..], 32, self.journal_start);
        p64(&mut b[..], 40, self.ibm_start);
        p64(&mut b[..], 48, self.dbm_start);
        p64(&mut b[..], 56, self.itable_start);
        p64(&mut b[..], 64, self.data_start);
        let c = crc32(&b[..72]);
        p32(&mut b[..], 72, c);
        b
    }
    pub(crate) fn decode(b: &Block) -> R<Super> {
        if g64(b, 0) != MAGIC {
            return Err(FsError::BadMagic);
        }
        if g32(b, 72) != crc32(&b[..72]) {
            return Err(FsError::BadChecksum);
        }
        if g32(b, 8) != VERSION || g32(b, 12) != BS as u32 {
            return Err(FsError::BadGeometry(
                "unsupported version or block size".into(),
            ));
        }
        let g = Geometry {
            total_blocks: g64(b, 16),
            inode_count: g32(b, 24),
            journal_blocks: g32(b, 28),
        };
        let sb = Super::layout(&g)?;
        if sb.encode()[..72] != b[..72] {
            return Err(FsError::BadGeometry(
                "stored layout disagrees with geometry".into(),
            ));
        }
        Ok(sb)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Inode {
    pub(crate) kind: u8,
    pub(crate) nlink: u16,
    pub(crate) mode: u16,
    pub(crate) size: u64,
    pub(crate) mtime: u64,
    pub(crate) ctime: u64,
    pub(crate) direct: [u32; ND],
    pub(crate) ind: u32,
    pub(crate) dind: u32,
}
impl Inode {
    pub(crate) fn encode(&self, out: &mut [u8]) {
        out[..INODE_SIZE].fill(0);
        out[0] = self.kind;
        p16(out, 2, self.nlink);
        p16(out, 4, self.mode);
        p64(out, 8, self.size);
        p64(out, 16, self.mtime);
        p64(out, 24, self.ctime);
        for (i, d) in self.direct.iter().enumerate() {
            p32(out, 32 + 4 * i, *d);
        }
        p32(out, 80, self.ind);
        p32(out, 84, self.dind);
    }
    pub(crate) fn decode(b: &[u8]) -> Inode {
        let mut direct = [0u32; ND];
        for (i, d) in direct.iter_mut().enumerate() {
            *d = g32(b, 32 + 4 * i);
        }
        Inode {
            kind: b[0],
            nlink: g16(b, 2),
            mode: g16(b, 4),
            size: g64(b, 8),
            mtime: g64(b, 16),
            ctime: g64(b, 24),
            direct,
            ind: g32(b, 80),
            dind: g32(b, 84),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(journal_blocks: u32) -> Geometry {
        Geometry {
            total_blocks: 256,
            inode_count: 64,
            journal_blocks,
        }
    }

    #[test]
    fn the_superblock_reads_back_and_its_checksum_catches_a_flipped_bit() {
        let sb = Super::layout(&geometry(64)).unwrap();
        let mut b = sb.encode();
        assert_eq!(Super::decode(&b), Ok(sb));
        b[17] ^= 0x10; // inside total_blocks
        assert_eq!(Super::decode(&b), Err(FsError::BadChecksum));
    }

    #[test]
    fn the_regions_follow_each_other_in_the_documented_order() {
        let sb = Super::layout(&geometry(64)).unwrap();
        assert_eq!(sb.journal_start, 1);
        assert_eq!(sb.ibm_start, 1 + 64);
        assert_eq!(sb.dbm_start, sb.ibm_start + 1);
        assert!(sb.dbm_start < sb.itable_start && sb.itable_start < sb.data_start);
        assert!(matches!(
            Super::layout(&geometry(MIN_JOURNAL - 1)),
            Err(FsError::BadGeometry(_))
        ));
    }

    #[test]
    fn an_inode_reads_back_from_its_128_bytes() {
        let mut i = Inode {
            kind: K_FILE,
            nlink: 3,
            mode: 0o644,
            size: 123_456,
            mtime: 7,
            ctime: 8,
            ind: 99,
            dind: 100,
            ..Default::default()
        };
        i.direct[0] = 41;
        i.direct[ND - 1] = 42;
        let mut raw = [0xFFu8; INODE_SIZE];
        i.encode(&mut raw);
        assert_eq!(Inode::decode(&raw), i);
    }
}
