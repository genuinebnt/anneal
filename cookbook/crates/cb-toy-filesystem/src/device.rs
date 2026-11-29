//! Block devices. A device only knows "read block n", "write block n" and "sync" (a barrier: everything written
//! before it is durable before anything written after it). Writes between two syncs may be lost, torn or
//! reordered by a real disk; `FaultDevice` in `fault.rs` models exactly that.
//!
//! Two real devices live here: a file used through pread/pwrite, and a disk in memory.

use std::fs::{File, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;

use crate::block::{BS, Block};
use crate::errors::{FsError, R};

/// A device of fixed-size blocks. `sync` is a barrier: every write before it is durable before any write after it.
pub trait BlockDevice {
    fn num_blocks(&self) -> u64;
    fn read_block(&mut self, n: u64, buf: &mut Block) -> R<()>;
    fn write_block(&mut self, n: u64, buf: &Block) -> R<()>;
    fn sync(&mut self) -> R<()>;
}
/// A borrowed device, for a caller that must still have it after a call fails.
impl<D: BlockDevice> BlockDevice for &mut D {
    fn num_blocks(&self) -> u64 {
        (**self).num_blocks()
    }
    fn read_block(&mut self, n: u64, buf: &mut Block) -> R<()> {
        (**self).read_block(n, buf)
    }
    fn write_block(&mut self, n: u64, buf: &Block) -> R<()> {
        (**self).write_block(n, buf)
    }
    fn sync(&mut self) -> R<()> {
        (**self).sync()
    }
}

/// A block device in a real file, used through positioned reads and writes (pread/pwrite).
pub struct FileDevice {
    file: File,
    blocks: u64,
}
impl FileDevice {
    /// Creates (or empties) the file at `path` and sizes it to `blocks` blocks.
    pub fn create(path: &PathBuf, blocks: u64) -> R<FileDevice> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .map_err(io_err)?;
        file.set_len(blocks * BS as u64).map_err(io_err)?;
        Ok(FileDevice { file, blocks })
    }
    /// Opens an existing image; its length gives the number of blocks.
    pub fn open(path: &PathBuf) -> R<FileDevice> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(io_err)?;
        let blocks = file.metadata().map_err(io_err)?.len() / BS as u64;
        Ok(FileDevice { file, blocks })
    }
}
fn io_err(e: std::io::Error) -> FsError {
    FsError::Io(e.to_string())
}
impl BlockDevice for FileDevice {
    fn num_blocks(&self) -> u64 {
        self.blocks
    }
    fn read_block(&mut self, n: u64, buf: &mut Block) -> R<()> {
        if n >= self.blocks {
            return Err(FsError::Io(format!("read past end: block {n}")));
        }
        self.file.read_exact_at(buf, n * BS as u64).map_err(io_err)
    }
    fn write_block(&mut self, n: u64, buf: &Block) -> R<()> {
        if n >= self.blocks {
            return Err(FsError::Io(format!("write past end: block {n}")));
        }
        self.file.write_all_at(buf, n * BS as u64).map_err(io_err)
    }
    fn sync(&mut self) -> R<()> {
        self.file.sync_data().map_err(io_err)
    }
}

/// A block device in memory. Every write is durable at once.
#[derive(Clone)]
pub struct MemDisk {
    pub(crate) data: Vec<u8>,
}
impl MemDisk {
    /// A zeroed disk of `blocks` blocks.
    pub fn new(blocks: u64) -> MemDisk {
        MemDisk {
            data: vec![0; blocks as usize * BS],
        }
    }
    /// A disk holding `data`, a whole image (a multiple of the block size).
    pub fn from_image(data: Vec<u8>) -> MemDisk {
        MemDisk { data }
    }
}
impl BlockDevice for MemDisk {
    fn num_blocks(&self) -> u64 {
        (self.data.len() / BS) as u64
    }
    fn read_block(&mut self, n: u64, buf: &mut Block) -> R<()> {
        let o = (n as usize)
            .checked_mul(BS)
            .filter(|o| o.checked_add(BS).is_some_and(|end| end <= self.data.len()))
            .ok_or_else(|| FsError::Io(format!("read past end: block {n}")))?;
        buf.copy_from_slice(&self.data[o..o + BS]);
        Ok(())
    }
    fn write_block(&mut self, n: u64, buf: &Block) -> R<()> {
        let o = (n as usize)
            .checked_mul(BS)
            .filter(|o| o.checked_add(BS).is_some_and(|end| end <= self.data.len()))
            .ok_or_else(|| FsError::Io(format!("write past end: block {n}")))?;
        self.data[o..o + BS].copy_from_slice(buf);
        Ok(())
    }
    fn sync(&mut self) -> R<()> {
        Ok(())
    }
}
