//! A larger collection: recall and plan choice per filter, after deletes, updates and compaction; snapshot round
//! trips and bit flips; and hostile snapshots that pass the checksum.

use std::collections::BTreeMap;

use crate::checks::model::{Oracle, oracle_vector};
use crate::checks::support::{random_meta, test_schema};
use crate::config::Config;
use crate::db::Db;
use crate::error::DbError;
use crate::filter_parser::Parser;
use crate::query::Query;
use crate::schema::{Meta, Metric, Record, Value};
use crate::util::{Rng, crc32};

// ============================================================ verification: larger collection ============================================================
const FILTERS: [&str; 5] = [
    "",
    "price < 800",
    "price in 100..399",
    "cat = \"jazz\" and live = true",
    "price < 6 or (cat = \"folk\" and price in 500..520)",
];
/// Mean recall@10 per filter against brute force; every hit is checked against the oracle.
pub(crate) fn measure(db: &Db, oracle: &Oracle, queries: &[Vec<f32>], label: &str) -> Vec<f64> {
    println!(
        "  {label}\n    {:<52} {:>8} {:>9} {:>13}  plans flat/pre/post/in (fallbacks)",
        "filter", "matches", "recall@10", "dist calls/q"
    );
    let mut out = vec![];
    for text in FILTERS {
        let filter = (!text.is_empty()).then(|| Parser::parse(text).unwrap());
        let before: BTreeMap<_, _> = db.metrics.rows().into_iter().collect();
        let mut recall = 0.0;
        for q in queries {
            let mut b = Query::builder().vector(q).top_k(10);
            if let Some(f) = &filter {
                b = b.filter(f.clone());
            }
            let got = db.search("big", &b.build().unwrap()).unwrap();
            let want = oracle_vector(oracle, Metric::L2, q, filter.as_ref(), 10);
            assert_eq!(got.len(), want.len(), "never short");
            assert!(
                got.iter().all(|h| oracle
                    .get(&h.id)
                    .is_some_and(|r| filter.as_ref().is_none_or(|f| f.matches(&r.meta)))),
                "dead or non-matching hit for '{text}'"
            );
            recall += want
                .iter()
                .filter(|w| got.iter().any(|g| g.id == w.id))
                .count() as f64
                / want.len().max(1) as f64;
        }
        recall /= queries.len() as f64;
        let after: BTreeMap<_, _> = db.metrics.rows().into_iter().collect();
        let d = |k: &str| after[k] - before[k];
        let matches = oracle
            .values()
            .filter(|r| filter.as_ref().is_none_or(|f| f.matches(&r.meta)))
            .count();
        println!(
            "    {:<52} {matches:>8} {recall:>9.3} {:>13}  {}/{}/{}/{} ({})",
            if text.is_empty() { "(none)" } else { text },
            d("distance_calls") / queries.len() as u64,
            d("plan_flat"),
            d("plan_pre"),
            d("plan_post"),
            d("plan_in"),
            d("plan_fallback")
        );
        out.push(recall);
    }
    out
}
pub fn large_collection(rng: &mut Rng) {
    let (n, dim) = (6000u64, 24usize);
    let cfg = Config {
        flush_at: 1500,
        max_segments: 6,
        ..Config::default()
    };
    let db = Db::new(cfg.clone());
    db.create_collection("big", test_schema(dim, Metric::L2))
        .unwrap();
    let centres: Vec<f32> = (0..25 * dim).map(|_| rng.gauss() * 1.5).collect();
    let point = |rng: &mut Rng| -> Vec<f32> {
        let c = rng.below(25);
        (0..dim)
            .map(|d| centres[c * dim + d] + rng.gauss())
            .collect()
    };
    let meta = |rng: &mut Rng| -> Meta {
        let mut m = random_meta(rng);
        m.insert("price".into(), Value::Int(rng.below(1000) as i64));
        m
    };
    let mut oracle = Oracle::new();
    for id in 0..n + 100 {
        let r = Record {
            vector: point(rng),
            meta: meta(rng),
        };
        db.insert("big", id, &r.vector, r.meta.clone()).unwrap();
        oracle.insert(id, r);
    }
    db.flush("big").unwrap(); // the last 100 rows become a small segment without a graph
    let queries: Vec<Vec<f32>> = (0..60).map(|_| point(rng)).collect();
    println!(
        "\n=== larger collection: {} rows, {dim} dims, l2 ===",
        oracle.len()
    );
    let first = measure(&db, &oracle, &queries, "after load");
    for name in ["plan_flat", "plan_pre", "plan_post", "plan_in"] {
        assert!(
            db.metrics.rows().iter().any(|r| r.0 == name && r.1 > 0),
            "{name} was never used"
        );
    }
    for id in 0..n {
        if id % 4 == 0 {
            db.delete("big", id).unwrap();
            oracle.remove(&id);
        } else if id % 10 == 1 {
            let r = Record {
                vector: point(rng),
                meta: meta(rng),
            };
            db.upsert("big", id, &r.vector, r.meta.clone()).unwrap();
            oracle.insert(id, r);
        }
    }
    let churned = measure(
        &db,
        &oracle,
        &queries,
        "after deleting 25% and updating about 5% (automatic compaction on)",
    );
    db.flush("big").unwrap(); // compaction merges segments only; the memtable has to become one first
    assert!(db.compact("big", true).unwrap());
    let compacted = measure(&db, &oracle, &queries, "after full compaction");
    for recalls in [&first, &churned, &compacted] {
        assert!(
            recalls.iter().all(|&r| r >= 0.98),
            "recall@10 below 0.98: {recalls:?}"
        );
    }
    {
        let g = db.inner.read().unwrap();
        let c = &g.collections["big"];
        assert_eq!(
            (c.segments.len(), c.segments[0].dead.count(), c.mem.len()),
            (1, 0, 0),
            "full compaction leaves one clean segment"
        );
    }
    // snapshot/restore: bytes and answers are identical
    let snap = db.snapshot_bytes().unwrap();
    let back = Db::restore(&snap, cfg.clone()).unwrap();
    assert!(
        back.snapshot_bytes().unwrap() == snap,
        "snapshot -> restore -> snapshot must be bit-exact"
    );
    for q in &queries {
        let query = Query::builder()
            .vector(q)
            .filter_str("price < 500")
            .build()
            .unwrap();
        assert_eq!(db.search("big", &query), back.search("big", &query));
    }
    for _ in 0..100 {
        let mut bad = snap.clone();
        let at = rng.below(bad.len());
        bad[at] ^= 1 << rng.below(8);
        assert!(
            Db::restore(&bad, cfg.clone()).is_err(),
            "bit flip at {at} accepted"
        );
    }
    assert!(
        [0, 3, 11, snap.len() / 2, snap.len() - 1]
            .iter()
            .all(|&l| Db::restore(&snap[..l], cfg.clone()).is_err())
    );
    let mut newer = snap.clone();
    newer[4] = 9;
    let body = newer.len() - 4;
    let crc = crc32(&newer[..body]);
    newer[body..].copy_from_slice(&crc.to_le_bytes());
    assert_eq!(Db::restore(&newer, cfg).err(), Some(DbError::Version(9)));
    println!(
        "  snapshot: {} KiB, bit-exact round trip, 100 bit flips and 5 truncations rejected, future version reported",
        snap.len() / 1024
    );
}

/// A checksum only catches accidents. The decoder itself must survive bytes that pass it: patch, re-checksum, load, query.
pub fn test_hostile_snapshots(rng: &mut Rng) {
    let cfg = Config {
        flush_at: 20,
        flat_threshold: 8,
        exact_scan_limit: 2,
        ..Config::default()
    };
    let db = Db::new(cfg.clone());
    db.create_collection("m", test_schema(3, Metric::L2))
        .unwrap();
    for id in 0..50 {
        db.insert(
            "m",
            id,
            &[rng.gauss(), rng.gauss(), rng.gauss()],
            random_meta(rng),
        )
        .unwrap();
    }
    let snap = db.snapshot_bytes().unwrap();
    let (trials, mut loaded) = (3000, 0);
    for _ in 0..trials {
        let mut bad = snap[..snap.len() - 4].to_vec();
        for _ in 0..1 + rng.below(4) {
            let at = 4 + rng.below(bad.len() - 4);
            bad[at] = if rng.chance(0.5) {
                0xff
            } else {
                rng.next_u64() as u8
            };
        }
        let crc = crc32(&bad);
        bad.extend_from_slice(&crc.to_le_bytes());
        if let Ok(h) = Db::restore(&bad, cfg.clone()) {
            loaded += 1;
            let _ = h.search(
                "m",
                &Query::builder()
                    .vector(&[0.0, 0.0, 0.0])
                    .filter_str("price >= 0")
                    .build()
                    .unwrap(),
            );
            let _ = h.search("m", &Query::builder().text("red blue").build().unwrap());
        }
    }
    println!(
        "hostile snapshots with valid checksums: {trials} loads and queries without a panic ({loaded} were accepted as well formed)"
    );
}
