//! Part B: a 4000-vector store in 8 segments, with 40% deletes and 10% updates. It measures recall before and after
//! compaction, restarts and compares every result, and round-trips and damages the segment format.

use std::collections::BTreeMap;

use crate::checks::support::{clustered, exact_topk, recall};
use crate::format::{FormatError, crc32};
use crate::graph::Graph;
use crate::segment::Cfg;
use crate::store::Store;
use crate::util::Rng;

pub fn part_b_large_scenario() {
    println!("\n=== PART B: LSM store, 4000 vectors in 8 segments, 40% deleted, 10% updated ===");
    let mut rng = Rng::new(0x873_B);
    let cfg = Cfg {
        dim: 16,
        m: 12,
        efc: 64,
        ef: 24,
        flush_at: 500,
        flat_threshold: 64,
    };
    let data = clustered(4000 + 200, 16, 25, &mut rng);
    let queries = data[4000..].to_vec();
    let mut store = Store::open_empty(cfg.clone());
    let mut oracle: BTreeMap<u64, Vec<f32>> = BTreeMap::new(); // ordered: the driver iterates it, runs must repeat exactly
    for i in 0..4000u64 {
        store.put(i, &data[i as usize]).unwrap();
        oracle.insert(i, data[i as usize].clone());
    }
    assert_eq!(store.segs.len(), 8);
    for id in 0..4000u64 {
        if rng.unit() < 0.4 {
            assert!(store.delete(id));
            oracle.remove(&id);
        }
    }
    let ids: Vec<u64> = oracle.keys().copied().collect();
    let updated: Vec<u64> = ids.into_iter().filter(|_| rng.unit() < 0.14).collect();
    for id in updated {
        let v: Vec<f32> = (0..16).map(|_| rng.gauss() * 3.0).collect();
        store.put(id, &v).unwrap(); // update: old copy dies in its segment, new one enters the memtable
        oracle.insert(id, v);
    }
    assert_eq!(store.live_len(), oracle.len());
    let measure = |s: &Store, label: &str| -> (f64, f64) {
        let (mut r, mut calls) = (0.0, 0u64);
        for q in &queries {
            let (res, c) = s.search(q, 10);
            let got: Vec<u64> = res.iter().map(|p| p.1).collect();
            assert!(
                got.iter().all(|id| oracle.contains_key(id)),
                "{label}: deleted id returned"
            );
            let mut uniq = got.clone();
            uniq.sort();
            uniq.dedup();
            assert_eq!(uniq.len(), got.len(), "{label}: duplicate ids");
            r += recall(
                &got,
                &exact_topk(q, &oracle, 10)
                    .iter()
                    .map(|p| p.1)
                    .collect::<Vec<_>>(),
            );
            calls += c;
        }
        let (r, c) = (
            r / queries.len() as f64,
            calls as f64 / queries.len() as f64,
        );
        println!(
            "{label:<28} segments={} live={} recall@10 {r:.3}  dist calls/q {c:.0}",
            s.segs.len(),
            s.live_len()
        );
        (r, c)
    };
    let (r_before, c_before) = measure(&store, "before compaction");
    // restart (no flush): must reproduce byte-identical behaviour
    let res_before: Vec<Vec<(f32, u64)>> = queries.iter().map(|q| store.search(q, 10).0).collect();
    let disk = store.into_disk();
    let mut store = Store::recover(disk, cfg.clone()).unwrap();
    let res_after: Vec<Vec<(f32, u64)>> = queries.iter().map(|q| store.search(q, 10).0).collect();
    assert_eq!(
        res_before, res_after,
        "recovery must reproduce identical results"
    );
    println!(
        "restart: replayed {} WAL records, results identical for {} queries",
        store.stats.wal_replayed,
        queries.len()
    );
    store.compact().unwrap();
    let (r_after, c_after) = measure(&store, "after compaction");
    assert!(r_after >= 0.9, "recall after compaction {r_after:.3}");
    assert!(
        r_after + 0.02 >= r_before,
        "compaction must not make recall worse"
    );
    println!(
        "compaction rewrote {} vectors; distance calls/q {c_before:.0} -> {c_after:.0}",
        store.stats.vectors_rewritten
    );

    // bit-exact round trip of every segment, and identical search results from the parsed copy
    store.flush().unwrap();
    for s in &store.segs {
        let bytes = s.graph.to_bytes();
        let back = Graph::from_bytes(&bytes).unwrap();
        assert_eq!(
            back.to_bytes(),
            bytes,
            "serialise -> parse -> serialise must be bit-exact"
        );
        assert_eq!(
            back.search_live(&queries[0], 10, 24).0.len(),
            10.min(back.n())
        );
        let (ra, rb) = (
            s.graph.search_raw(&queries[1], 24, &|_| true),
            back.search_raw(&queries[1], 24, &|_| true),
        );
        assert_eq!(ra.0, rb.0);
    }
    // every single-bit flip in a sample of positions is detected; header damage gives specific errors
    let bytes = store.segs[0].graph.to_bytes();
    for _ in 0..300 {
        let (pos, bit) = (rng.below(bytes.len()), rng.below(8));
        let mut bad = bytes.clone();
        bad[pos] ^= 1 << bit;
        assert!(
            Graph::from_bytes(&bad).is_err(),
            "bit flip at byte {pos} bit {bit} went undetected"
        );
    }
    let mut v2 = bytes.clone();
    v2[4] = 2;
    let c = crc32(&v2[..v2.len() - 4]);
    let l = v2.len();
    v2[l - 4..].copy_from_slice(&c.to_le_bytes());
    assert_eq!(Graph::from_bytes(&v2).err(), Some(FormatError::Version(2)));
    assert_eq!(
        Graph::from_bytes(&bytes[..bytes.len() - 10])
            .err()
            .map(|e| matches!(e, FormatError::Checksum { .. } | FormatError::Truncated)),
        Some(true)
    );
    assert_eq!(
        Graph::from_bytes(b"XXXX1234").err(),
        Some(FormatError::BadMagic)
    );
    println!(
        "snapshot format: {} bytes/segment-0, bit-exact round trip, 300 sampled bit flips all rejected, version/magic/truncation errors typed",
        bytes.len()
    );
}
