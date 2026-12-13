//! The toll of a system call, and writing and reading the same data in fewer of them.
//!
//! [`Counting`] wraps a `File` and counts the `write`, `write_vectored` and `read` calls that reach it. Because `File` forwards
//! each straight to the kernel, the count is the number of system calls, and it is exact: it does not depend on the machine.
//! A run of `strace -c` agrees (see the README).
//!
//! Five ways to write 1,000,000 records of 16 bytes: one `write` per record, a `BufWriter` of 8 KiB, a `BufWriter` of 64 KiB,
//! `write_vectored` of 64 records at a time straight from where they sit (no copy into a buffer), and one `write` of the
//! whole thing. Every variant writes the same bytes, and a test reads the file back and compares it.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, IoSlice, Read, Write};
use std::path::Path;

pub const RECORD: usize = 16;

pub struct Counting<F> {
    inner: F,
    pub writes: u64,
    pub vectored: u64,
    pub reads: u64,
}

impl<F> Counting<F> {
    pub fn new(inner: F) -> Self {
        Counting { inner, writes: 0, vectored: 0, reads: 0 }
    }
    pub fn calls(&self) -> u64 {
        self.writes + self.vectored + self.reads
    }
}

impl<F: Write> Write for Counting<F> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.writes += 1;
        self.inner.write(b)
    }
    fn write_vectored(&mut self, b: &[IoSlice<'_>]) -> io::Result<usize> {
        self.vectored += 1;
        self.inner.write_vectored(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<F: Read> Read for Counting<F> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.reads += 1;
        self.inner.read(b)
    }
}

/// Record `i`: its number in the first eight bytes, a function of it in the last eight.
pub fn record(i: u64) -> [u8; RECORD] {
    let mut r = [0u8; RECORD];
    r[..8].copy_from_slice(&i.to_le_bytes());
    r[8..].copy_from_slice(&i.wrapping_mul(0x9E3779B97F4A7C15).to_le_bytes());
    r
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteWay {
    PerRecord,
    Buffered8K,
    Buffered64K,
    Vectored64,
    OneBigWrite,
}

/// Writes `n` records to `path` and returns the number of system calls made.
pub fn write_records(path: &Path, n: u64, way: WriteWay) -> io::Result<u64> {
    let mut f = Counting::new(File::create(path)?);
    match way {
        WriteWay::PerRecord => {
            for i in 0..n {
                f.write_all(&record(i))?;
            }
        }
        WriteWay::Buffered8K | WriteWay::Buffered64K => {
            let cap = if way == WriteWay::Buffered8K { 8 * 1024 } else { 64 * 1024 };
            let mut w = BufWriter::with_capacity(cap, &mut f);
            for i in 0..n {
                w.write_all(&record(i))?;
            }
            w.flush()?;
        }
        WriteWay::Vectored64 => {
            // The records already exist in memory, in one array; the slices point into it and nothing is copied.
            let all: Vec<[u8; RECORD]> = (0..n).map(record).collect();
            for chunk in all.chunks(64) {
                let mut slices: Vec<IoSlice<'_>> = chunk.iter().map(|r| IoSlice::new(r)).collect();
                let mut rest: &mut [IoSlice<'_>] = &mut slices;
                while !rest.is_empty() {
                    let k = f.write_vectored(rest)?;
                    IoSlice::advance_slices(&mut rest, k);
                }
            }
        }
        WriteWay::OneBigWrite => {
            let mut all = Vec::with_capacity(n as usize * RECORD);
            for i in 0..n {
                all.extend_from_slice(&record(i));
            }
            f.write_all(&all)?;
        }
    }
    Ok(f.calls())
}

/// True if the file holds exactly records 0..n in order.
pub fn file_is_right(path: &Path, n: u64) -> io::Result<bool> {
    let bytes = std::fs::read(path)?;
    if bytes.len() as u64 != n * RECORD as u64 {
        return Ok(false);
    }
    Ok(bytes.chunks_exact(RECORD).enumerate().all(|(i, c)| c == record(i as u64)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadWay {
    PerRecord,
    Buffered64K,
    WholeFile,
}

/// Reads every record and returns (hash of the bytes, system calls).
pub fn read_records(path: &Path, way: ReadWay) -> io::Result<(u64, u64)> {
    let mut h = crate::FNV_START;
    let mut f = Counting::new(File::open(path)?);
    match way {
        ReadWay::PerRecord => {
            let mut buf = [0u8; RECORD];
            while f.read_exact(&mut buf).is_ok() {
                h = crate::fnv(&buf, h);
            }
        }
        ReadWay::Buffered64K => {
            let mut r = BufReader::with_capacity(64 * 1024, &mut f);
            let mut buf = [0u8; RECORD];
            while r.read_exact(&mut buf).is_ok() {
                h = crate::fnv(&buf, h);
            }
        }
        ReadWay::WholeFile => {
            let mut all = Vec::new();
            f.read_to_end(&mut all)?;
            h = crate::fnv(&all, h);
        }
    }
    Ok((h, f.calls()))
}

/// Nanoseconds for one system call that does nothing: the toll.
pub fn syscall_floor() -> f64 {
    crate::ns_per(1000.0, || {
        let mut s = 0i64;
        for _ in 0..1000 {
            s += crate::sys::getppid();
        }
        std::hint::black_box(s)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("cb-io-{}-{name}", std::process::id()))
    }

    #[test]
    fn every_write_variant_produces_the_same_file_and_the_expected_call_counts() {
        let n = 50_000u64;
        let p = tmp("w");
        let want = [
            (WriteWay::PerRecord, n),
            (WriteWay::Buffered8K, n * 16 / 8192 + 1),
            (WriteWay::Buffered64K, (n * 16).div_ceil(65536)),
            (WriteWay::Vectored64, n.div_ceil(64)),
            (WriteWay::OneBigWrite, 1),
        ];
        for (way, calls) in want {
            let got = write_records(&p, n, way).unwrap();
            assert!(file_is_right(&p, n).unwrap(), "{way:?}");
            // A write may be short or a flush may add one call; allow one either way, but not more.
            assert!(got.abs_diff(calls) <= 1, "{way:?}: {got} calls, expected about {calls}");
        }
        std::fs::remove_file(p).ok();
    }

    #[test]
    fn every_read_variant_sees_the_same_bytes() {
        let n = 20_000u64;
        let p = tmp("r");
        write_records(&p, n, WriteWay::OneBigWrite).unwrap();
        let (a, ca) = read_records(&p, ReadWay::PerRecord).unwrap();
        let (b, cb) = read_records(&p, ReadWay::Buffered64K).unwrap();
        let (c, cc) = read_records(&p, ReadWay::WholeFile).unwrap();
        assert_eq!((a, b), (b, c));
        assert!(ca >= n && cb < 20 && cc < 40, "{ca} {cb} {cc}");
        std::fs::remove_file(p).ok();
    }

    #[test]
    fn a_system_call_costs_far_more_than_a_function_call() {
        let t = syscall_floor();
        assert!(t > 30.0, "getppid took {t} ns");
    }
}
