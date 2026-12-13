//! Helpers for the checks: a seeded generator, a temporary folder, random keys and a bloom audit.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::Result;
use crate::record::Key;
use crate::store::Store;

// ---------- test harness ----------
pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// A fresh folder under the system's temporary directory, named after `tag` and the process id, removed on drop.
/// Use a different tag for each test: tests of one run share the process id.
pub struct TempDir(PathBuf);
impl TempDir {
    pub fn new(tag: &str) -> std::io::Result<TempDir> {
        let p = std::env::temp_dir().join(format!("{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p)?;
        Ok(TempDir(p))
    }
}
impl TempDir {
    pub fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn rand_key(rng: &mut Rng) -> Key {
    format!("k{:03}", rng.below(200)).into_bytes()
}

/// every key stored in a table must pass its bloom filter; absent keys should mostly be rejected. Returns (false positives, probes).
pub(crate) fn check_blooms(store: &Store) -> Result<(usize, usize)> {
    let (mut fp, mut probes) = (0, 0);
    for t in &store.tables {
        for (k, _) in t.read_all()? {
            assert!(t.bloom.may_contain(&k), "bloom false negative for {k:?}");
        }
        for i in 0..200 {
            probes += 1;
            fp += t.bloom.may_contain(format!("absent-{i}").as_bytes()) as usize;
        }
    }
    Ok((fp, probes))
}
