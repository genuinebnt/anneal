//! Part D: four reader threads search while one writer inserts, deletes and compacts. Compaction does its merge work
//! off the lock (`compact_prepare`) and takes the write lock only to swap (`compact_commit`).

use std::collections::HashSet;
use std::sync::{Arc, RwLock};

use crate::checks::support::clustered;
use crate::segment::Cfg;
use crate::store::Store;
use crate::util::Rng;

pub fn part_d_concurrency(pass: u64) {
    let cfg = Cfg {
        dim: 8,
        m: 8,
        efc: 48,
        ef: 100,
        flush_at: 150,
        flat_threshold: 32,
    };
    let mut rng = Rng::new(0x873_D + pass);
    let base = clustered(600, 8, 10, &mut rng);
    let mut store = Store::open_empty(cfg.clone());
    for (i, v) in base.iter().enumerate() {
        store.put(i as u64, v).unwrap();
    }
    let doomed: HashSet<u64> = (0..600u64).filter(|i| i % 3 == 0).collect();
    for &id in &doomed {
        store.delete(id);
    }
    let shared = Arc::new(RwLock::new(store));
    let base = Arc::new(base);
    let doomed = Arc::new(doomed);
    let mut handles = vec![];
    for t in 0..4u64 {
        let (shared, base, doomed) = (shared.clone(), base.clone(), doomed.clone());
        handles.push(std::thread::spawn(move || {
            let mut rng = Rng::new(0xABCD + t * 7 + pass);
            let mut checked = 0;
            for _ in 0..300 {
                let pick = 1 + 3 * rng.below(199); // an id that is never deleted (i % 3 != 0)
                let q = base[pick].clone();
                let (res, _) = shared.read().unwrap().search(&q, 5);
                assert_eq!(res.len(), 5);
                assert!(
                    res.iter().all(|p| !doomed.contains(&p.1)),
                    "reader saw a deleted id"
                );
                assert!(
                    res.windows(2).all(|w| w[0].0 <= w[1].0),
                    "results not sorted"
                );
                let mut ids: Vec<u64> = res.iter().map(|p| p.1).collect();
                ids.sort();
                ids.dedup();
                assert_eq!(ids.len(), 5, "duplicate id in results");
                assert_eq!(
                    res[0].1, pick as u64,
                    "a stable acknowledged vector must be found at distance 0"
                );
                assert_eq!(res[0].0, 0.0);
                checked += 1;
            }
            checked
        }));
    }
    // single writer: inserts, deletes, and compacts with the prepare/commit split (merge work happens OFF the lock)
    let mut wrng = Rng::new(0xFEED + pass);
    for round in 0..8u64 {
        {
            let mut w = shared.write().unwrap();
            for j in 0..100u64 {
                let v: Vec<f32> = (0..8).map(|_| wrng.gauss()).collect();
                w.put(10_000 + round * 100 + j, &v).unwrap();
            }
            for j in 0..20u64 {
                w.delete(10_000 + round * 100 + j * 3);
            }
        }
        if round % 2 == 1 {
            let prepared = shared.read().unwrap().compact_prepare();
            if let Some(p) = prepared {
                // meanwhile the world moves on: a delete and an update that the prepared segment cannot know about
                let mut w = shared.write().unwrap();
                w.delete(10_000 + round * 100 + 1);
                w.put(10_000 + round * 100 + 2, &[0.5; 8]).unwrap();
                w.compact_commit(p).unwrap();
                assert!(
                    w.get(10_000 + round * 100 + 1).is_none(),
                    "delete during compaction was resurrected"
                );
                assert_eq!(
                    w.get(10_000 + round * 100 + 2),
                    Some(vec![0.5; 8]),
                    "update during compaction was lost"
                );
            }
        }
    }
    let total: i32 = handles.into_iter().map(|h| h.join().unwrap()).sum();
    assert_eq!(total, 1200);
    let w = shared.read().unwrap();
    assert!(w.stats.compactions >= 2);
}
