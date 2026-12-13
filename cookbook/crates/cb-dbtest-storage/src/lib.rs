//! RECIPE 4201 (database testing): testing storage engines: the key-value store, the LSM tree and the buffer pool.
//! LEVEL: advanced
//! Use in: proving that a log, a memtable, sorted files and a page cache never lose, invent or reorder data.
//!
//! WHAT: a storage engine makes four promises: what you wrote is what you read back, a crash keeps a prefix of what you
//! wrote, damaged bytes are noticed rather than returned, and the cache never hands out a page that belongs to someone
//! else. Each promise is a test shape below, run against code that already exists in this cookbook.
//!
//! HOW: the tests live in `tests/`. This file holds the helpers they share: a self-cleaning temp directory, the
//! operation type of the key-value workload and the model it is compared with.
//!
//! VERIFIED: `cargo test --release -p cb-dbtest-storage` (model runs of thousands of operations, a crash at every byte of a
//! log, hundreds of corruptions, three compaction policies compared, four threads on a 6-frame pool).
//!
//! Read: https://github.com/facebook/rocksdb/wiki/Stress-test (RocksDB db_stress and crash tests; from memory, UNVERIFIED),
//! https://www.sqlite.org/testing.html (SQLite's own account of how it is tested) and
//! https://www.usenix.org/system/files/conference/osdi14/osdi14-paper-pillai.pdf (Pillai et al., crash consistency)

use dbtest_kit::{Op, Rng};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A directory under the system temp dir that is removed on drop, even when a test fails.
pub struct TempDir(pub PathBuf);
impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!("dbtest-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One step of a key-value workload. `Reopen` drops the store and opens the directory again: a clean restart.
#[derive(Clone, Debug)]
pub enum KvOp {
    Put(Vec<u8>, Vec<u8>),
    Delete(Vec<u8>),
    Get(Vec<u8>),
    Scan(Vec<u8>, Vec<u8>),
    Flush,
    Compact,
    Reopen,
}

impl Op for KvOp {
    fn generate(rng: &mut Rng, _step: usize) -> KvOp {
        // 12 distinct keys: small enough that puts, deletes and reads keep hitting the same keys, which is where bugs live
        let key = |r: &mut Rng| format!("k{:02}", r.below(12)).into_bytes();
        match rng.below(20) {
            0..=7 => {
                let n = rng.below(40) as usize;
                KvOp::Put(key(rng), rng.bytes(n))
            }
            8..=10 => KvOp::Delete(key(rng)),
            11..=14 => KvOp::Get(key(rng)),
            15 => KvOp::Scan(key(rng), key(rng)),
            16 => KvOp::Flush,
            17 => KvOp::Compact,
            _ => KvOp::Reopen,
        }
    }
}

/// The model: a `BTreeMap`. It is the whole specification of what the store must answer.
pub type KvModel = BTreeMap<Vec<u8>, Vec<u8>>;

/// The model's answer to `Scan(from, to)`: keys in `[from, to)`.
pub fn model_scan(m: &KvModel, from: &[u8], to: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    if from >= to {
        return Vec::new();
    }
    m.range(from.to_vec()..to.to_vec()).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// Apply a workload to a real store and to the model, comparing every read. `Err` names the first disagreement.
pub fn run_kv(ops: &[KvOp], flush_threshold: usize) -> Result<(), String> {
    use mini_kv_store::Store;
    let dir = TempDir::new("kv");
    let mut store = Store::open(dir.path(), flush_threshold).map_err(|e| e.to_string())?;
    let mut model = KvModel::new();
    for (i, op) in ops.iter().enumerate() {
        let io = |e: mini_kv_store::KvError| format!("step {i} {op:?}: {e}");
        match op {
            KvOp::Put(k, v) => {
                store.put(k, v).map_err(io)?;
                model.insert(k.clone(), v.clone());
            }
            KvOp::Delete(k) => {
                store.delete(k).map_err(io)?;
                model.remove(k);
            }
            KvOp::Get(k) => {
                let got = store.get(k).map_err(io)?;
                if got.as_ref() != model.get(k) {
                    return Err(format!("step {i}: get({k:?}) = {got:?}, model = {:?}", model.get(k)));
                }
            }
            KvOp::Scan(a, b) => {
                let got = store.scan(a, b).map_err(io)?;
                if got != model_scan(&model, a, b) {
                    return Err(format!("step {i}: scan({a:?},{b:?}) differs from the model"));
                }
            }
            KvOp::Flush => store.flush().map_err(io)?,
            KvOp::Compact => store.compact().map_err(io)?,
            KvOp::Reopen => {
                drop(store);
                store = Store::open(dir.path(), flush_threshold).map_err(|e| format!("step {i} reopen: {e}"))?;
            }
        }
    }
    // the final check: every key of the model, and a full scan, after one more restart
    drop(store);
    let mut store = Store::open(dir.path(), flush_threshold).map_err(|e| e.to_string())?;
    let full = store.scan(b"", b"\xff").map_err(|e| e.to_string())?;
    if full != model_scan(&model, b"", b"\xff") {
        return Err("final full scan differs from the model".into());
    }
    for (k, v) in &model {
        if store.get(k).map_err(|e| e.to_string())?.as_ref() != Some(v) {
            return Err(format!("final get({k:?}) lost a value"));
        }
    }
    Ok(())
}
