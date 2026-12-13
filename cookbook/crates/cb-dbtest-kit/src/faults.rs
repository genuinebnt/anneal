//! Cheap ways to break bytes and I/O. Real engines build far richer versions; these are enough to find real bugs.
use crate::Rng;
use std::io::{self, Write};

/// Flip one random bit. Detects: missing checksums, decoders that trust lengths.
pub fn flip_bit(data: &mut [u8], rng: &mut Rng) {
    if data.is_empty() {
        return;
    }
    let i = rng.below(data.len() as u64) as usize;
    data[i] ^= 1 << rng.below(8);
}

/// Keep only the first `n` bytes: a crash in the middle of an append.
pub fn truncate(data: &[u8], n: usize) -> Vec<u8> {
    data[..n.min(data.len())].to_vec()
}

/// A torn page write: the first `done` bytes are the new page, the rest is still the old page.
pub fn torn_write(old: &[u8], new: &[u8], done: usize) -> Vec<u8> {
    assert_eq!(old.len(), new.len());
    let mut out = old.to_vec();
    out[..done.min(new.len())].copy_from_slice(&new[..done.min(new.len())]);
    out
}

/// A writer that accepts `budget` bytes and then fails every call: "disk full" or "device gone".
pub struct FailAfter<W: Write> {
    pub inner: W,
    pub budget: usize,
    pub failed: bool,
}

impl<W: Write> FailAfter<W> {
    pub fn new(inner: W, budget: usize) -> Self {
        FailAfter { inner, budget, failed: false }
    }
}

impl<W: Write> Write for FailAfter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.budget == 0 {
            self.failed = true;
            return Err(io::Error::other("injected: no space left on device"));
        }
        let n = buf.len().min(self.budget); // a short write first, like a real full disk
        self.budget -= n;
        self.inner.write(&buf[..n])
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::other("injected: flush after failure"));
        }
        self.inner.flush()
    }
}

/// Every prefix length where a crash could cut an append of `len` bytes, plus a few interior points.
pub fn cut_points(len: usize) -> impl Iterator<Item = usize> {
    0..=len
}
