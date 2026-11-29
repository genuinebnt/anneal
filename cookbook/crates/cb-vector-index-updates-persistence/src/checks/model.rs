//! Part C: the model test. 1500 random operation sequences, with clean restarts, torn WAL appends and crashes in the
//! middle of a flush or a compaction, are checked step by step against a `BTreeMap` oracle.

use std::collections::BTreeMap;

use crate::checks::support::exact_topk;
use crate::disk::encode_wal;
use crate::segment::Cfg;
use crate::store::{Fail, Store};
use crate::util::Rng;

#[derive(Debug, Clone)]
enum Op {
    Put(u64),
    Delete(u64),
    Search,
    Flush,
    Compact,
    Restart,
    TornPut(u64, usize),
    CrashFlush,
    CrashCompact,
}

pub fn part_c_model_test() {
    let cfg = Cfg {
        dim: 6,
        m: 6,
        efc: 32,
        ef: 200,
        flush_at: 8,
        flat_threshold: 7,
    };
    let (mut ops_total, mut crashes, mut searches, mut graph_segments_searched) = (0, 0, 0, 0);
    for seq in 0..1500u64 {
        let mut rng = Rng::new(0x873_C ^ (seq.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1));
        let mut store = Store::open_empty(cfg.clone());
        let mut oracle: BTreeMap<u64, Vec<f32>> = BTreeMap::new(); // ordered: the driver iterates it, runs must repeat exactly
        let mut log: Vec<Op> = vec![];
        for _ in 0..60 {
            let r = rng.below(100);
            let op = match r {
                0..=34 => Op::Put(rng.below(40) as u64),
                35..=49 => Op::Delete(rng.below(40) as u64),
                50..=69 => Op::Search,
                70..=74 => Op::Flush,
                75..=79 => Op::Compact,
                80..=87 => Op::Restart,
                88..=92 => Op::TornPut(rng.below(40) as u64, 1 + rng.below(60)),
                93..=96 => Op::CrashFlush,
                _ => Op::CrashCompact,
            };
            log.push(op.clone());
            ops_total += 1;
            let ctx = || format!("sequence {seq}, ops {log:?}");
            let restart = |store: Store, crashed: bool| -> Store {
                let _ = crashed;
                Store::recover(store.into_disk(), cfg.clone())
                    .unwrap_or_else(|e| panic!("recovery failed: {e:?}"))
            };
            match op {
                Op::Put(id) => {
                    let v: Vec<f32> = (0..6).map(|_| rng.gauss()).collect();
                    store.put(id, &v).unwrap();
                    oracle.insert(id, v);
                }
                Op::Delete(id) => {
                    assert_eq!(store.delete(id), oracle.remove(&id).is_some(), "{}", ctx());
                }
                Op::Search => {
                    searches += 1;
                    let q: Vec<f32> = (0..6).map(|_| rng.gauss()).collect();
                    let k = 1 + rng.below(6);
                    let (got, _) = store.search(&q, k);
                    let want = exact_topk(&q, &oracle, k);
                    assert!(
                        got.iter().all(|p| oracle.contains_key(&p.1)),
                        "deleted id returned: {}",
                        ctx()
                    );
                    assert_eq!(
                        got.iter().map(|p| p.1).collect::<Vec<_>>(),
                        want.iter().map(|p| p.1).collect::<Vec<_>>(),
                        "inexact: {}",
                        ctx()
                    );
                    graph_segments_searched += store
                        .segs
                        .iter()
                        .filter(|s| s.graph.n() > cfg.flat_threshold)
                        .count();
                }
                Op::Flush => store.flush().unwrap(),
                Op::Compact => store.compact().unwrap(),
                Op::Restart => {
                    crashes += 1;
                    store = restart(store, false);
                }
                Op::TornPut(id, cut) => {
                    // a crash in the middle of appending a WAL record: never acknowledged, must vanish after recovery
                    let v: Vec<f32> = (0..6).map(|_| rng.gauss()).collect();
                    let rec = encode_wal(1, id, Some(&v));
                    let cut = cut.min(rec.len() - 1);
                    store.disk.wal.extend_from_slice(&rec[..cut]);
                    crashes += 1;
                    store = restart(store, true);
                }
                Op::CrashFlush => {
                    store.fail = Some(Fail::AfterFileBeforeManifest);
                    let crashed = store.flush().is_err();
                    store.fail = None;
                    crashes += 1;
                    let _ = crashed;
                    store = restart(store, true);
                }
                Op::CrashCompact => {
                    store.fail = Some(Fail::AfterFileBeforeManifest);
                    let crashed = store.compact().is_err();
                    store.fail = None;
                    crashes += 1;
                    let _ = crashed;
                    store = restart(store, true);
                }
            }
            if matches!(
                op,
                Op::Restart | Op::TornPut(..) | Op::CrashFlush | Op::CrashCompact
            ) {
                // acknowledged writes survive: every oracle id is present, with its exact vector, and findable by search
                assert_eq!(
                    store.live_len(),
                    oracle.len(),
                    "live count after recovery: {}",
                    ctx()
                );
                for (id, v) in &oracle {
                    assert_eq!(
                        store.get(*id).as_ref(),
                        Some(v),
                        "lost or stale vector {id}: {}",
                        ctx()
                    );
                }
                if let Some((id, v)) = oracle.iter().next() {
                    assert_eq!(
                        store.search(v, 1).0[0].1,
                        *id,
                        "acknowledged insert not findable: {}",
                        ctx()
                    );
                }
                assert!(
                    store
                        .disk
                        .files
                        .keys()
                        .all(|g| store.segs.iter().any(|s| s.gid == *g)),
                    "orphan files survived recovery"
                );
            }
        }
        // final check: all ids findable
        for (id, v) in &oracle {
            let (r, _) = store.search(v, 1);
            assert_eq!(
                r[0].1, *id,
                "sequence {seq}: id {id} not findable at the end"
            );
        }
    }
    println!(
        "\n=== PART C: 1500 sequences, {ops_total} ops ({searches} exact-checked searches, {crashes} crash/restarts, {graph_segments_searched} graph-segment searches) all matched the oracle ==="
    );
}
