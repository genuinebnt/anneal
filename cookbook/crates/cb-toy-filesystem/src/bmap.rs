//! The file block map: 12 direct pointers, one single-indirect and one double-indirect block. Then file data:
//! block-granular read-modify-write. Holes read as zeros and are never allocated by reads.

use crate::block::{BS, Block, g32, p32};
use crate::device::BlockDevice;
use crate::errors::{FsError, R};
use crate::fs::Fs;
use crate::layout::{Inode, MAX_FILE_SIZE, ND, PPB};

impl<D: BlockDevice> Fs<D> {
    fn ptr_slot(&mut self, blk: u32, idx: u64, alloc: bool) -> R<u32> {
        let mut b = self.rd(self.check_data_blk(blk)? as u64)?;
        let p = g32(&b[..], idx as usize * 4);
        if p != 0 {
            return self.check_data_blk(p);
        }
        if !alloc {
            return Ok(0);
        }
        let n = self.alloc_block()?;
        p32(&mut b[..], idx as usize * 4, n);
        self.wr(blk as u64, &b);
        Ok(n)
    }
    /// logical block -> disk block (0 = hole). With `alloc`, missing blocks (and pointer blocks) are allocated and zeroed.
    pub(crate) fn bmap(&mut self, ino: &mut Inode, lbn: u64, alloc: bool) -> R<u32> {
        if lbn < ND as u64 {
            let p = ino.direct[lbn as usize];
            if p == 0 && alloc {
                ino.direct[lbn as usize] = self.alloc_block()?;
            }
            return if ino.direct[lbn as usize] == 0 {
                Ok(0)
            } else {
                self.check_data_blk(ino.direct[lbn as usize])
            };
        }
        let l = lbn - ND as u64;
        if l < PPB {
            if ino.ind == 0 {
                if !alloc {
                    return Ok(0);
                }
                ino.ind = self.alloc_block()?;
            }
            return self.ptr_slot(ino.ind, l, alloc);
        }
        let l = l - PPB;
        if l < PPB * PPB {
            if ino.dind == 0 {
                if !alloc {
                    return Ok(0);
                }
                ino.dind = self.alloc_block()?;
            }
            let mid = self.ptr_slot(ino.dind, l / PPB, alloc)?;
            if mid == 0 {
                return Ok(0);
            }
            return self.ptr_slot(mid, l % PPB, alloc);
        }
        Err(FsError::FileTooBig)
    }
    pub(crate) fn collect(&mut self, blk: u32, depth: u32, out: &mut Vec<u32>) -> R<()> {
        self.check_data_blk(blk)?;
        // a sound tree cannot own more blocks than the disk has; pointer blocks that repeat each other could name millions
        if out.len() as u64 >= self.sb.total_blocks {
            return Err(FsError::Corrupt(
                "a file owns more blocks than the disk has".into(),
            ));
        }
        out.push(blk);
        if depth == 0 {
            return Ok(());
        }
        let b = self.rd(blk as u64)?;
        for i in 0..PPB as usize {
            let p = g32(&b[..], i * 4);
            if p != 0 {
                self.collect(p, depth - 1, out)?;
            }
        }
        Ok(())
    }
    /// every block owned by the inode: data blocks plus pointer blocks
    pub(crate) fn file_blocks(&mut self, ino: &Inode) -> R<Vec<u32>> {
        let mut out = Vec::new();
        for d in ino.direct.iter().filter(|d| **d != 0) {
            self.collect(*d, 0, &mut out)?;
        }
        if ino.ind != 0 {
            self.collect(ino.ind, 1, &mut out)?;
        }
        if ino.dind != 0 {
            self.collect(ino.dind, 2, &mut out)?;
        }
        Ok(out)
    }
    /// free everything at logical block >= keep inside a subtree; returns the (possibly cleared) pointer
    fn free_range(&mut self, blk: u32, depth: u32, keep: u64) -> R<u32> {
        if depth == 0 {
            if keep == 0 {
                self.free_block(blk)?;
                return Ok(0);
            }
            return Ok(blk);
        }
        let mut b = self.rd(self.check_data_blk(blk)? as u64)?;
        let span = PPB.pow(depth - 1);
        let mut changed = false;
        for i in 0..PPB {
            let p = g32(&b[..], i as usize * 4);
            if p == 0 {
                continue;
            }
            let start = i * span;
            if start >= keep {
                self.free_range(p, depth - 1, 0)?;
                p32(&mut b[..], i as usize * 4, 0);
                changed = true;
            } else if start + span > keep {
                let np = self.free_range(p, depth - 1, keep - start)?;
                if np != p {
                    p32(&mut b[..], i as usize * 4, np);
                    changed = true;
                }
            }
        }
        if keep == 0 {
            self.free_block(blk)?;
            return Ok(0);
        }
        if changed {
            self.wr(blk as u64, &b);
        }
        Ok(blk)
    }
    /// release all blocks at logical index >= keep (truncate / unlink)
    pub(crate) fn free_from(&mut self, ino: &mut Inode, keep: u64) -> R<()> {
        for i in 0..ND {
            if i as u64 >= keep && ino.direct[i] != 0 {
                self.free_block(ino.direct[i])?;
                ino.direct[i] = 0;
            }
        }
        if ino.ind != 0 {
            ino.ind = self.free_range(ino.ind, 1, keep.saturating_sub(ND as u64))?;
        }
        if ino.dind != 0 {
            ino.dind = self.free_range(ino.dind, 2, keep.saturating_sub(ND as u64 + PPB))?;
        }
        Ok(())
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // file data: block-granular read-modify-write; holes read as zeros and are never allocated by reads
    // ---------------------------------------------------------------------------------------------------------------------
    pub(crate) fn read_data(&mut self, ino: &Inode, off: u64, len: usize) -> R<Vec<u8>> {
        if off >= ino.size {
            return Ok(Vec::new());
        }
        let n = (len as u64).min(ino.size - off) as usize;
        let mut out = vec![0u8; n];
        let mut tmp = ino.clone();
        let mut pos = 0;
        while pos < n {
            let abs = off + pos as u64;
            let (lbn, bo) = (abs / BS as u64, (abs % BS as u64) as usize);
            let take = (BS - bo).min(n - pos);
            let blk = self.bmap(&mut tmp, lbn, false)?;
            if blk != 0 {
                let b = self.rd(blk as u64)?;
                out[pos..pos + take].copy_from_slice(&b[bo..bo + take]);
            }
            pos += take;
        }
        Ok(out)
    }
    pub(crate) fn write_data(&mut self, num: u32, ino: &mut Inode, off: u64, data: &[u8]) -> R<()> {
        let end = off
            .checked_add(data.len() as u64)
            .ok_or(FsError::FileTooBig)?;
        if end > MAX_FILE_SIZE {
            return Err(FsError::FileTooBig);
        }
        let mut pos = 0;
        while pos < data.len() {
            let abs = off + pos as u64;
            let (lbn, bo) = (abs / BS as u64, (abs % BS as u64) as usize);
            let take = (BS - bo).min(data.len() - pos);
            let blk = self.bmap(ino, lbn, true)? as u64;
            if take == BS {
                self.wr(blk, <&Block>::try_from(&data[pos..pos + BS]).unwrap());
            } else {
                let mut b = self.rd(blk)?; // read-modify-write of a partial block
                b[bo..bo + take].copy_from_slice(&data[pos..pos + take]);
                self.wr(blk, &b);
            }
            pos += take;
        }
        ino.size = ino.size.max(end);
        ino.mtime = self.now;
        ino.ctime = self.now;
        self.store_inode(num, ino)
    }
}

#[cfg(test)]
mod tests {
    use crate::block::BS;
    use crate::checks::new_mem_fs;

    #[test]
    fn the_thirteenth_block_needs_an_indirect_block_and_holes_cost_nothing() {
        let mut fs = new_mem_fs(256, 16);
        fs.create("/f").unwrap();
        fs.write("/f", 11 * BS as u64, b"direct").unwrap();
        assert_eq!(
            fs.stat("/f").unwrap().blocks,
            1,
            "logical blocks 0..11 are holes"
        );
        fs.write("/f", 12 * BS as u64, b"indirect").unwrap();
        assert_eq!(
            fs.stat("/f").unwrap().blocks,
            3,
            "a data block plus the pointer block"
        );
        assert_eq!(fs.read("/f", 0, 4).unwrap(), vec![0; 4]);
        assert_eq!(fs.read("/f", 12 * BS as u64, 8).unwrap(), b"indirect");
        assert_eq!(fs.stat("/f").unwrap().blocks, 3, "reads allocate nothing");
    }
}
