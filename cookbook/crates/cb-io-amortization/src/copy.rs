//! Copying a file: through user space, and not.
//!
//! A `read` and a `write` loop moves every byte twice: from the kernel's page cache into a buffer in the process, then from the
//! buffer back into the kernel. Two copies and two system calls per buffer. `sendfile` asks the kernel to move the bytes
//! between the two files itself, so no byte enters the process and one call moves a large range. `std::io::copy` between
//! two `File`s uses `copy_file_range` on Linux, which does the same job.
//!
//! The comparison reports system calls (counted exactly in the loop and the `sendfile` path) and wall time. Every variant
//! copies the same source, and each result is hashed and compared with the source.

use crate::sys;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::Path;

/// Writes `len` bytes of a repeatable pattern.
pub fn make_source(path: &Path, len: usize) -> io::Result<()> {
    let mut f = io::BufWriter::new(File::create(path)?);
    let mut x = 0x1234_5678_9abc_def0u64;
    let mut chunk = vec![0u8; 1 << 16];
    let mut left = len;
    while left > 0 {
        for c in chunk.chunks_exact_mut(8) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            c.copy_from_slice(&x.to_le_bytes());
        }
        let n = left.min(chunk.len());
        f.write_all(&chunk[..n])?;
        left -= n;
    }
    f.flush()
}

pub fn hash_file(path: &Path) -> io::Result<u64> {
    let mut f = File::open(path)?;
    let mut buf = vec![0u8; 1 << 20];
    let mut h = crate::FNV_START;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(h);
        }
        h = crate::fnv(&buf[..n], h);
    }
}

/// Read into a buffer of `buf` bytes and write it out. Returns the number of system calls.
pub fn copy_loop(src: &Path, dst: &Path, buf: usize) -> io::Result<u64> {
    let (mut a, mut b) = (File::open(src)?, File::create(dst)?);
    let mut v = vec![0u8; buf];
    let mut calls = 0;
    loop {
        let n = a.read(&mut v)?;
        calls += 1;
        if n == 0 {
            return Ok(calls);
        }
        b.write_all(&v[..n])?;
        calls += 1;
    }
}

/// `sendfile` from `src` to `dst`, asking for up to `chunk` bytes per call. Returns the number of calls.
pub fn copy_sendfile(src: &Path, dst: &Path, chunk: usize) -> io::Result<u64> {
    let (a, b) = (File::open(src)?, File::create(dst)?);
    let mut calls = 0;
    loop {
        // SAFETY: both descriptors are open for the whole call; a null offset uses and advances the source's file position.
        let n = unsafe { sys::sendfile(b.as_raw_fd(), a.as_raw_fd(), std::ptr::null_mut(), chunk) };
        calls += 1;
        match n {
            0 => return Ok(calls),
            n if n < 0 => return Err(io::Error::last_os_error()),
            _ => {}
        }
    }
}

/// `std::io::copy` between files, which uses `copy_file_range` on Linux.
pub fn copy_std(src: &Path, dst: &Path) -> io::Result<u64> {
    let (mut a, mut b) = (File::open(src)?, File::create(dst)?);
    io::copy(&mut a, &mut b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("cb-copy-{}-{name}", std::process::id()))
    }

    #[test]
    fn every_copy_matches_the_source_and_the_call_counts_follow_the_buffer() {
        let len = 4 * 1024 * 1024 + 123;
        let (s, d) = (tmp("src"), tmp("dst"));
        make_source(&s, len).unwrap();
        let want = hash_file(&s).unwrap();
        assert_eq!(std::fs::metadata(&s).unwrap().len(), len as u64);
        for buf in [4096usize, 64 * 1024, 1 << 20] {
            let calls = copy_loop(&s, &d, buf).unwrap();
            assert_eq!(hash_file(&d).unwrap(), want, "loop {buf}");
            let expect = 2 * len.div_ceil(buf) as u64 + 1;
            assert_eq!(calls, expect, "buffer {buf}");
        }
        let calls = copy_sendfile(&s, &d, 1 << 30).unwrap();
        assert_eq!(hash_file(&d).unwrap(), want);
        assert!(calls <= 3, "sendfile took {calls} calls");
        assert_eq!(copy_std(&s, &d).unwrap(), len as u64);
        assert_eq!(hash_file(&d).unwrap(), want);
        std::fs::remove_file(s).ok();
        std::fs::remove_file(d).ok();
    }

    #[test]
    fn copying_an_empty_file_works() {
        let (s, d) = (tmp("e-src"), tmp("e-dst"));
        make_source(&s, 0).unwrap();
        assert_eq!(copy_loop(&s, &d, 4096).unwrap(), 1);
        assert_eq!(copy_sendfile(&s, &d, 4096).unwrap(), 1);
        std::fs::remove_file(s).ok();
        std::fs::remove_file(d).ok();
    }
}
