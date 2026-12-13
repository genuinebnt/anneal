//! Readers against a writer that updates, deletes and compacts: no torn, stale, deleted or filtered row is seen.

use std::sync::atomic::Ordering::Relaxed;

use crate::checks::support::test_schema;
use crate::collection::build_compaction;
use crate::config::Config;
use crate::db::Db;
use crate::query::Query;
use crate::schema::{Meta, Metric, Value};
use crate::util::Rng;

// ============================================================ verification: concurrency ============================================================
pub fn stress_pass(pass: u64) {
    let cfg = Config {
        flush_at: 60,
        flat_threshold: 16,
        exact_scan_limit: 8,
        max_segments: 3,
        ..Config::default()
    };
    let db = Db::new(cfg.clone());
    db.create_collection("s", test_schema(8, Metric::L2))
        .unwrap();
    let mut rng = Rng::new(1000 + pass);
    let stable: Vec<Vec<f32>> = (0..150)
        .map(|_| (0..8).map(|_| rng.gauss()).collect())
        .collect();
    let with_price = |p: i64| Meta::from([("price".to_string(), Value::Int(p))]);
    for (i, v) in stable.iter().enumerate() {
        db.insert("s", i as u64, v, with_price(1)).unwrap();
    }
    for id in 500..560u64 {
        db.insert("s", id, &stable[(id - 500) as usize], with_price(1))
            .unwrap();
        db.delete("s", id).unwrap(); // gone before any reader starts: must never reappear
    }
    // TOKEN stores version v as the vector [v; 8] and price = BASE + v. The offset keeps its price away from the values the
    // readers filter on: without it, version 1 legitimately matches `price = 1` for a moment.
    const TOKEN: u64 = 999;
    const BASE: i64 = 100;
    db.upsert("s", TOKEN, &[0.0; 8], with_price(BASE)).unwrap();
    std::thread::scope(|scope| {
        for t in 0..4u64 {
            let (db, stable) = (&db, &stable);
            scope.spawn(move || {
                let mut rng = Rng::new(7 + t + pass * 11);
                let mut last_version = 0;
                for _ in 0..150 {
                    // one writer replaces TOKEN: a read must see one whole version, and versions must never go backwards
                    let r = db
                        .get("s", TOKEN)
                        .unwrap()
                        .expect("an upsert never leaves a gap");
                    let Value::Int(price) = r.meta["price"] else {
                        panic!("bad meta")
                    };
                    let version = price - BASE;
                    assert!(r.vector.iter().all(|&x| x == version as f32), "torn read");
                    assert!(version >= last_version, "time went backwards");
                    last_version = version;
                    let pick = rng.below(stable.len());
                    // exact mode: acknowledged, untouched rows are always findable
                    let q = Query::builder()
                        .vector(&stable[pick])
                        .top_k(1)
                        .exact(true)
                        .filter_str("price = 1")
                        .build()
                        .unwrap();
                    let got = db.search("s", &q).unwrap();
                    assert_eq!((got[0].id, got[0].score), (pick as u64, 0.0));
                    // approximate mode: only safety properties, because which state we see depends on scheduling
                    let q = Query::builder()
                        .vector(&stable[pick])
                        .top_k(8)
                        .filter_str("price = 1")
                        .build()
                        .unwrap();
                    let got = db.search("s", &q).unwrap();
                    assert_eq!(got.len(), 8);
                    // only the stable rows have price 1: this excludes deleted rows, churn rows (price 2) and TOKEN
                    assert!(
                        got.iter().all(|h| h.id < stable.len() as u64),
                        "deleted or filtered row returned: {got:?}"
                    );
                    assert!(
                        got.windows(2)
                            .all(|w| (w[0].score, w[0].id) < (w[1].score, w[1].id))
                    );
                }
            });
        }
        // the single writer
        for round in 1..=300i64 {
            let id = 2000 + rng.below(100) as u64;
            if rng.chance(0.3) {
                db.delete("s", id).unwrap();
            } else {
                db.upsert(
                    "s",
                    id,
                    &(0..8).map(|_| rng.gauss()).collect::<Vec<_>>(),
                    with_price(2),
                )
                .unwrap();
            }
            db.upsert("s", TOKEN, &[round as f32; 8], with_price(BASE + round))
                .unwrap();
            if round % 90 == 0
                && let Some(plan) = db.plan_compaction("s", true).unwrap()
            {
                let job = build_compaction(plan, &cfg); // no lock held: readers keep going
                db.commit_compaction(job).unwrap();
            }
        }
    });
    assert!(db.metrics.compactions.load(Relaxed) >= 1);
}
