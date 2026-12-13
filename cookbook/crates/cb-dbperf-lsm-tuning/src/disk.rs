//! Tables on a real device. One file per table, blocks back to back, written as the merge produces them and made durable
//! (`sync_data`, which is `F_FULLFSYNC` on Apple targets) before the table is used. On macOS the files are written and read
//! with `F_NOCACHE`, so a read after a flush comes from the drive and not from memory; elsewhere the page cache is in the
//! path and the numbers are not device numbers.

use crate::lsm::{Entry, Val};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

/// Bytes written to the file at once.
const WRITE_CHUNK: usize = 1 << 20;

fn uncached(f: &File) {
    #[cfg(target_os = "macos")]
    dbperf_dio::mac::no_cache(f).expect("F_NOCACHE");
    #[cfg(not(target_os = "macos"))]
    let _ = f;
}

fn encode(block: &[Entry], out: &mut Vec<u8>) {
    for e in block {
        out.extend_from_slice(&e.key.to_le_bytes());
        match &e.val {
            Val::Inline(b) => {
                out.push(0);
                out.extend_from_slice(&(b.len() as u32).to_le_bytes());
                out.extend_from_slice(b);
            }
            Val::Ptr { off, len } => {
                out.push(1);
                out.extend_from_slice(&len.to_le_bytes());
                out.extend_from_slice(&off.to_le_bytes());
            }
        }
    }
}

fn take<const N: usize>(b: &mut &[u8]) -> [u8; N] {
    let (head, tail) = b.split_at(N);
    *b = tail;
    head.try_into().expect("N bytes")
}

fn decode(mut b: &[u8]) -> Vec<Entry> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let key = u64::from_le_bytes(take(&mut b));
        let [tag] = take(&mut b);
        let len = u32::from_le_bytes(take(&mut b));
        let val = if tag == 0 {
            let (v, tail) = b.split_at(len as usize);
            b = tail;
            Val::Inline(v.into())
        } else {
            Val::Ptr { off: u64::from_le_bytes(take(&mut b)), len }
        };
        out.push(Entry { key, val });
    }
    out
}

/// A table being written.
pub struct TableWriter {
    file: File,
    path: PathBuf,
    buf: Vec<u8>,
    end: u64,
    /// Where each block starts; the last entry is where the next one would.
    offsets: Vec<u64>,
}

impl TableWriter {
    pub fn create(dir: &Path, id: u64) -> TableWriter {
        let path = dir.join(format!("{id}.sst"));
        let file = OpenOptions::new().write(true).create_new(true).open(&path).expect("new table file");
        uncached(&file);
        TableWriter { file, path, buf: Vec::with_capacity(WRITE_CHUNK + 4096), end: 0, offsets: vec![0] }
    }

    pub fn push_block(&mut self, block: &[Entry]) {
        let before = self.buf.len();
        encode(block, &mut self.buf);
        self.end += (self.buf.len() - before) as u64;
        self.offsets.push(self.end);
        if self.buf.len() >= WRITE_CHUNK {
            self.file.write_all(&self.buf).expect("table write");
            self.buf.clear();
        }
    }

    /// Write the rest, make it durable and reopen for reading.
    pub fn finish(mut self) -> TableFile {
        self.file.write_all(&self.buf).expect("table write");
        self.file.sync_data().expect("table sync");
        let file = File::open(&self.path).expect("reopen table");
        uncached(&file);
        TableFile { file, path: self.path, offsets: self.offsets }
    }
}

/// A finished table. The file is removed when the last reference to the table goes.
pub struct TableFile {
    file: File,
    path: PathBuf,
    offsets: Vec<u64>,
}

impl TableFile {
    pub fn blocks(&self) -> usize {
        self.offsets.len() - 1
    }

    pub fn read_block(&self, i: usize) -> Vec<Entry> {
        let mut buf = vec![0u8; (self.offsets[i + 1] - self.offsets[i]) as usize];
        self.file.read_exact_at(&mut buf, self.offsets[i]).expect("table read");
        decode(&buf)
    }
}

impl Drop for TableFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
