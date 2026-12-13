//! Shape 1: model-based testing. The simplest strong test in databases: a map in memory is the specification.
use dbtest_kit::run_model;
use dbtest_storage::{KvOp, run_kv};

#[test]
fn store_matches_a_btreemap_over_random_workloads() {
    // a tiny flush threshold, so most runs cross many flushes and compactions
    for threshold in [64, 512, 1 << 20] {
        if let Err(f) = run_model::<KvOp>(0..60, 120, |ops| run_kv(ops, threshold)) {
            panic!("seed {} (threshold {threshold}) shrank {} -> {} ops: {:#?}\n{}", f.seed, f.original_len, f.minimal.len(), f.minimal, f.message);
        }
    }
}

#[test]
fn a_hand_written_regression_stays_a_regression() {
    // The shape of a bug the store once had (see its README): delete, flush, compact, reopen. Keep every shrunk failure as a test like this.
    use KvOp::*;
    let k = b"k01".to_vec();
    let ops = vec![Put(k.clone(), b"v".to_vec()), Flush, Delete(k.clone()), Flush, Compact, Reopen, Get(k)];
    run_kv(&ops, 64).unwrap();
}

// Shape 6: resource invariants. Answers can be right while the engine leaks space; assert the cost too.
#[test]
fn compaction_reclaims_space_and_flush_empties_the_log() {
    use dbtest_storage::TempDir;
    use mini_kv_store::Store;
    let dir = TempDir::new("space");
    let mut s = Store::open(dir.path(), 1 << 20).unwrap();
    for i in 0..200u32 {
        s.put(format!("key{i:03}").as_bytes(), &[7u8; 64]).unwrap();
    }
    s.flush().unwrap();
    assert_eq!(s.wal_len(), 0, "a flushed memtable must not stay in the log");
    for i in 0..200u32 {
        s.delete(format!("key{i:03}").as_bytes()).unwrap();
    }
    s.flush().unwrap();
    let sst_bytes = |d: &std::path::Path| -> u64 {
        std::fs::read_dir(d).unwrap().map(|e| e.unwrap()).filter(|e| e.file_name().to_string_lossy().ends_with(".sst")).map(|e| e.metadata().unwrap().len()).sum()
    };
    let before = sst_bytes(dir.path());
    s.compact().unwrap();
    let after = sst_bytes(dir.path());
    assert!(after * 10 < before, "compaction kept {after} of {before} bytes although every key is deleted");
}
