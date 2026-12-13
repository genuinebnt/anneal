//! O_DIRECT needs the buffer address, the file offset and the length all aligned to the device's logical block
//! (512 B or 4 KiB). `AlignedBuf` gives a 4 KiB aligned buffer from `std::alloc`. The flag values are the Linux ones.

use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::fs::{File, OpenOptions};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::Path;

pub const ALIGN: usize = 4096;
#[cfg(any(target_arch = "aarch64", target_arch = "arm"))]
pub const O_DIRECT: i32 = 0o200000;
#[cfg(not(any(target_arch = "aarch64", target_arch = "arm")))]
pub const O_DIRECT: i32 = 0o40000;
pub const O_DSYNC: i32 = 0o10000;

pub struct AlignedBuf {
    ptr: *mut u8,
    len: usize,
}

unsafe impl Send for AlignedBuf {}

impl AlignedBuf {
    /// `len` is rounded up to a multiple of `ALIGN`.
    pub fn new(len: usize) -> AlignedBuf {
        let len = len.max(1).div_ceil(ALIGN) * ALIGN;
        let ptr = unsafe { alloc_zeroed(Layout::from_size_align(len, ALIGN).unwrap()) };
        assert!(!ptr.is_null());
        AlignedBuf { ptr, len }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn as_slice(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for AlignedBuf {
    fn drop(&mut self) {
        unsafe { dealloc(self.ptr, Layout::from_size_align(self.len, ALIGN).unwrap()) }
    }
}

/// Open for reading with O_DIRECT. `Err` when the file system refuses (tmpfs does).
pub fn open_direct_read(p: &Path) -> std::io::Result<File> {
    OpenOptions::new().read(true).custom_flags(O_DIRECT).open(p)
}

pub fn open_direct_write(p: &Path, dsync: bool) -> std::io::Result<File> {
    OpenOptions::new().read(true).write(true).create(true).custom_flags(O_DIRECT | if dsync { O_DSYNC } else { 0 }).open(p)
}

/// The byte a position holds in the test files: a function of the offset only, so any read can be checked alone.
pub fn pattern(off: u64) -> u8 {
    let x = off.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    (x >> 56) as u8
}

pub fn fill_pattern(buf: &mut [u8], off: u64) {
    for (i, b) in buf.iter_mut().enumerate() {
        *b = pattern(off + i as u64);
    }
}

pub fn check_pattern(buf: &[u8], off: u64) -> bool {
    buf.iter().enumerate().all(|(i, &b)| b == pattern(off + i as u64))
}

/// Write `bytes` of pattern to `p` through the page cache and sync it.
pub fn make_file(p: &Path, bytes: u64) -> std::io::Result<()> {
    let f = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(p)?;
    let mut buf = vec![0u8; 1 << 20];
    let mut off = 0;
    while off < bytes {
        let n = (bytes - off).min(buf.len() as u64) as usize;
        fill_pattern(&mut buf[..n], off);
        f.write_all_at(&buf[..n], off)?;
        off += n as u64;
    }
    f.sync_all()
}

/// Read `n` aligned blocks of `block` bytes at the given block numbers through `f`, return how many were correct.
pub fn read_blocks(f: &File, block: usize, blocks: &[u64], buf: &mut AlignedBuf) -> usize {
    let mut ok = 0;
    for &b in blocks {
        let off = b * block as u64;
        f.read_exact_at(&mut buf.as_mut_slice()[..block], off).expect("read");
        if check_pattern(&buf.as_slice()[..block], off) {
            ok += 1;
        }
    }
    ok
}
