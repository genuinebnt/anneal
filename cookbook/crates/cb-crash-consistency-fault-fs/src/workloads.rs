//! Deterministic workloads for the two real systems in this cookbook that touch files: the LSM store (`cb-mini-kv-store`) and
//! the on-disk B+tree (`cb-disk-btree-on-buffer-pool`). The `crash_workloads` binary runs one of them under `strace`; the same
//! scripts give the model (`state after k operations`) the recovery check compares against.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use disk_btree_on_buffer_pool::{BTree, FileStorage, Params};
use mini_kv_store::Store;

use crate::explore::Verdict;

pub const KV_FLUSH_BYTES: usize = 120;
pub const KV_OPS: usize = 48;

#[derive(Clone, Copy, Debug)]
pub enum KvOp {
    Put(u8, u8),
    Del(u8),
    Compact,
}

pub fn kv_script() -> Vec<KvOp> {
    let mut x = 12345u64;
    (0..KV_OPS)
        .map(|i| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let k = (x >> 33) as u8 % 12;
            match (x >> 40) % 10 {
                0..=6 => KvOp::Put(k, i as u8),
                7 | 8 => KvOp::Del(k),
                _ => KvOp::Compact,
            }
        })
        .collect()
}

fn kv_key(k: u8) -> Vec<u8> {
    format!("key{k:02}").into_bytes()
}

fn kv_val(v: u8) -> Vec<u8> {
    format!("value-{v:03}-padding-padding").into_bytes()
}

/// Run the script on `dir`, calling `ack(i)` after operation `i` returns.
pub fn run_kv(dir: &Path, mut ack: impl FnMut(usize)) {
    let mut s = Store::open(dir, KV_FLUSH_BYTES).expect("open");
    for (i, op) in kv_script().into_iter().enumerate() {
        match op {
            KvOp::Put(k, v) => s.put(&kv_key(k), &kv_val(v)).expect("put"),
            KvOp::Del(k) => s.delete(&kv_key(k)).expect("delete"),
            KvOp::Compact => s.compact().expect("compact"),
        }
        ack(i + 1);
    }
}

/// `models[k]` is the key-value state after the first `k` operations.
fn kv_models() -> Vec<BTreeMap<Vec<u8>, Vec<u8>>> {
    let mut m = BTreeMap::new();
    let mut out = vec![m.clone()];
    for op in kv_script() {
        match op {
            KvOp::Put(k, v) => {
                m.insert(kv_key(k), kv_val(v));
            }
            KvOp::Del(k) => {
                m.remove(&kv_key(k));
            }
            KvOp::Compact => {}
        }
        out.push(m.clone());
    }
    out
}

/// Recovery check for the LSM store: it must open, and what it holds must be the state after SOME prefix of the operations
/// (never a state that skips an earlier write while keeping a later one). Losing acknowledged operations is reported
/// separately as a durability loss, because this store documents that it does not sync its log.
pub fn check_kv(dir: &Path, acked: usize) -> Result<Verdict, String> {
    let mut s = Store::open(dir, KV_FLUSH_BYTES).map_err(|e| format!("recovery failed: {e}"))?;
    let got: BTreeMap<Vec<u8>, Vec<u8>> = s.scan(b"", b"\xff").map_err(|e| format!("scan failed: {e}"))?.into_iter().collect();
    for k in 0..12 {
        let want = got.get(&kv_key(k)).cloned();
        let seen = s.get(&kv_key(k)).map_err(|e| format!("get failed: {e}"))?;
        if want != seen {
            return Err(format!("get and scan disagree on key {k}"));
        }
    }
    let models = kv_models();
    let Some(k) = models.iter().rposition(|m| *m == got) else {
        return Err(format!("recovered {} keys that match no prefix of the operations", got.len()));
    };
    Ok(if k < acked { Verdict::DurabilityLoss { acked, recovered: k } } else { Verdict::Fine })
}

pub const BT_OPS: usize = 40;
pub const BT_PARAMS: (usize, usize) = (4, 4);
pub const BT_FRAMES: usize = 12;

pub fn bt_script() -> Vec<(bool, u64)> {
    let mut x = 777u64;
    (0..BT_OPS)
        .map(|i| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let k = (x >> 33) % 30;
            (i < BT_OPS * 2 / 3 || (x >> 40) % 10 < 3, k)
        })
        .collect()
}

pub fn run_btree(dir: &Path, mut ack: impl FnMut(usize)) {
    let t = BTree::open(Arc::new(FileStorage::open(dir).expect("storage")), BT_FRAMES, Params::new(BT_PARAMS.0, BT_PARAMS.1));
    for (i, (insert, k)) in bt_script().into_iter().enumerate() {
        if insert {
            t.insert(k, i as u64);
        } else {
            t.remove(k);
        }
        if i == BT_OPS / 2 {
            t.checkpoint();
        }
        ack(i + 1);
    }
}

fn bt_models() -> Vec<BTreeMap<u64, u64>> {
    let mut m = BTreeMap::new();
    let mut out = vec![m.clone()];
    for (i, (insert, k)) in bt_script().into_iter().enumerate() {
        if insert {
            m.insert(k, i as u64);
        } else {
            m.remove(&k);
        }
        out.push(m.clone());
    }
    out
}

/// Recovery check for the B+tree: it must open, pass its own structural check, and hold the state after some prefix.
pub fn check_btree(dir: &Path, acked: usize) -> Result<Verdict, String> {
    let storage = FileStorage::open(dir).map_err(|e| format!("open: {e}"))?;
    let result = std::panic::catch_unwind(|| {
        let t = BTree::open(Arc::new(storage), BT_FRAMES, Params::new(BT_PARAMS.0, BT_PARAMS.1));
        let shape = t.check().map_err(|e| format!("structure broken after recovery: {e}"))?;
        let got: BTreeMap<u64, u64> = t.to_vec().into_iter().collect();
        if got.len() != shape.entries {
            return Err("scan and structure disagree".to_string());
        }
        Ok(got)
    });
    let got = match result {
        Ok(r) => r?,
        Err(_) => return Err("recovery panicked".into()),
    };
    let Some(k) = bt_models().iter().rposition(|m| *m == got) else {
        return Err(format!("recovered {} keys that match no prefix of the operations", got.len()));
    };
    Ok(if k < acked { Verdict::DurabilityLoss { acked, recovered: k } } else { Verdict::Fine })
}
