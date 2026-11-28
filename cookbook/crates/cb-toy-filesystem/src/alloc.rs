//! Block access, the two bitmaps (a next-fit allocator over each) and the inode table.

use crate::block::{Block, zero_block};
use crate::device::BlockDevice;
use crate::errors::{FsError, R};
use crate::fs::Fs;
use crate::layout::{BITS, INODE_SIZE, INODES_PER_BLOCK, Inode, K_DIR, MAX_FILE_SIZE};

impl<D: BlockDevice> Fs<D> {
    pub(crate) fn rd(&mut self, n: u64) -> R<Box<Block>> {
        if self.poisoned {
            return Err(FsError::Poisoned);
        }
        if n >= self.sb.total_blocks {
            return Err(FsError::Corrupt(format!("block {n} out of range")));
        }
        self.cache.read(n)
    }
    pub(crate) fn wr(&mut self, n: u64, b: &Block) {
        self.cache.write(n, b);
    }
    pub(crate) fn bit_get(&mut self, start: u64, i: u64) -> R<bool> {
        let b = self.rd(start + i / BITS)?;
        let o = (i % BITS) as usize;
        Ok(b[o / 8] >> (o % 8) & 1 == 1)
    }
    pub(crate) fn bit_put(&mut self, start: u64, i: u64, v: bool) -> R<()> {
        let mut b = self.rd(start + i / BITS)?;
        let o = (i % BITS) as usize;
        if v {
            b[o / 8] |= 1 << (o % 8);
        } else {
            b[o / 8] &= !(1 << (o % 8));
        }
        self.wr(start + i / BITS, &b);
        Ok(())
    }
    /// NEXT-FIT: start scanning at `from` (where the last allocation ended) and wrap once; skips full bytes quickly.
    fn alloc_bit(&mut self, start: u64, nbits: u64, from: u64) -> R<Option<u64>> {
        let mut i = from % nbits;
        let mut remaining = nbits;
        while remaining > 0 {
            let bi = i / BITS;
            let end = ((bi + 1) * BITS).min(nbits);
            let mut blk = self.rd(start + bi)?;
            let mut j = i;
            while j < end {
                let o = (j % BITS) as usize;
                if o.is_multiple_of(8) && blk[o / 8] == 0xFF && j + 8 <= end {
                    j += 8;
                    continue;
                }
                if blk[o / 8] >> (o % 8) & 1 == 0 {
                    blk[o / 8] |= 1 << (o % 8);
                    self.wr(start + bi, &blk);
                    return Ok(Some(j));
                }
                j += 1;
            }
            remaining = remaining.saturating_sub(end - i);
            i = if end >= nbits { 0 } else { end };
        }
        Ok(None)
    }
    pub(crate) fn check_data_blk(&self, b: u32) -> R<u32> {
        if (b as u64) < self.sb.data_start || b as u64 >= self.sb.total_blocks {
            return Err(FsError::Corrupt(format!(
                "pointer to block {b} outside the data area"
            )));
        }
        Ok(b)
    }
    pub(crate) fn alloc_block(&mut self) -> R<u32> {
        let b = self
            .alloc_bit(self.sb.dbm_start, self.sb.total_blocks, self.blk_cursor)?
            .ok_or(FsError::NoSpace)?;
        self.blk_cursor = b + 1;
        self.wr(b, &zero_block()); // never expose stale bytes; costs nothing extra in the journal (one image per block)
        self.check_data_blk(b as u32)
    }
    pub(crate) fn free_block(&mut self, b: u32) -> R<()> {
        self.check_data_blk(b)?;
        if !self.bit_get(self.sb.dbm_start, b as u64)? {
            return Err(FsError::Corrupt(format!("double free of block {b}")));
        }
        self.bit_put(self.sb.dbm_start, b as u64, false)
    }
    /// Blocks the data bitmap marks as free.
    pub fn free_blocks(&mut self) -> R<u64> {
        let mut used = 0;
        for bi in 0..(self.sb.itable_start - self.sb.dbm_start) {
            let b = self.rd(self.sb.dbm_start + bi)?;
            let hi = ((bi + 1) * BITS).min(self.sb.total_blocks) - bi * BITS;
            used += (0..hi as usize)
                .filter(|o| b[o / 8] >> (o % 8) & 1 == 1)
                .count() as u64;
        }
        Ok(self.sb.total_blocks - used)
    }

    fn inode_pos(&self, ino: u32) -> R<(u64, usize)> {
        if ino == 0 || ino > self.sb.inode_count {
            return Err(FsError::Corrupt(format!("inode number {ino} out of range")));
        }
        Ok((
            self.sb.itable_start + ino as u64 / INODES_PER_BLOCK,
            (ino as u64 % INODES_PER_BLOCK) as usize * INODE_SIZE,
        ))
    }
    pub(crate) fn load_inode(&mut self, ino: u32) -> R<Inode> {
        let (blk, off) = self.inode_pos(ino)?;
        let b = self.rd(blk)?;
        let i = Inode::decode(&b[off..off + INODE_SIZE]);
        if i.kind > K_DIR || i.size > MAX_FILE_SIZE {
            return Err(FsError::Corrupt(format!("inode {ino} is damaged")));
        }
        Ok(i)
    }
    pub(crate) fn store_inode(&mut self, ino: u32, i: &Inode) -> R<()> {
        let (blk, off) = self.inode_pos(ino)?;
        let mut b = self.rd(blk)?;
        i.encode(&mut b[off..off + INODE_SIZE]);
        self.wr(blk, &b);
        Ok(())
    }
    pub(crate) fn alloc_inode(&mut self, kind: u8, nlink: u16) -> R<u32> {
        let n = self.sb.inode_count as u64 + 1;
        let ino = self
            .alloc_bit(self.sb.ibm_start, n, self.ino_cursor)?
            .ok_or(FsError::NoInodes)?;
        self.ino_cursor = ino + 1;
        let i = Inode {
            kind,
            nlink,
            mode: if kind == K_DIR { 0o755 } else { 0o644 },
            mtime: self.now,
            ctime: self.now,
            ..Default::default()
        };
        self.store_inode(ino as u32, &i)?;
        Ok(ino as u32)
    }
    pub(crate) fn free_inode(&mut self, ino: u32) -> R<()> {
        self.store_inode(ino, &Inode::default())?;
        self.bit_put(self.sb.ibm_start, ino as u64, false)
    }
    pub(crate) fn adjust_nlink(&mut self, ino: u32, delta: i32) -> R<()> {
        let mut i = self.load_inode(ino)?;
        let n = i.nlink as i32 + delta;
        if !(0..=u16::MAX as i32).contains(&n) {
            return Err(FsError::Invalid("link count out of range"));
        }
        i.nlink = n as u16;
        i.ctime = self.now;
        self.store_inode(ino, &i)
    }
}
