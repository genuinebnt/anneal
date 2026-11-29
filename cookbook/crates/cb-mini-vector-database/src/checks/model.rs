//! The model test: random operations over three metrics against a brute-force oracle, with flushes, compactions
//! that race writes, checkpoints, restarts, torn appends and crashes between snapshot and log truncation.

use std::collections::BTreeMap;

use crate::checks::support::{VOCAB, logical, random_filter, random_meta, test_schema};
use crate::collection::{SegHandle, build_compaction};
use crate::config::Config;
use crate::db::{CrashPoint, Db};
use crate::error::DbError;
use crate::filter::Filter;
use crate::query::{Hit, Query, rrf};
use crate::schema::{Meta, Metric, Record, Value};
use crate::text::tokenize;
use crate::util::Rng;

// ============================================================ verification: model test ============================================================
pub(crate) type Oracle = BTreeMap<u64, Record>;
pub(crate) fn oracle_vector(
    o: &Oracle,
    metric: Metric,
    q: &[f32],
    filter: Option<&Filter>,
    k: usize,
) -> Vec<Hit> {
    let q = metric.prepare(q, q.len()).unwrap();
    let mut all: Vec<(f32, u64)> = o
        .iter()
        .filter(|(_, r)| filter.is_none_or(|f| f.matches(&r.meta)))
        .map(|(id, r)| (metric.distance(&q, &r.vector), *id))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    all.into_iter()
        .take(k)
        .map(|(d, id)| Hit {
            id,
            score: d as f64,
        })
        .collect()
}
/// Naive BM25 written from the definition: every statistic recomputed from the raw documents.
fn oracle_bm25(o: &Oracle, text: &str, filter: Option<&Filter>) -> Vec<Hit> {
    let docs: BTreeMap<u64, Vec<String>> = o
        .iter()
        .map(|(id, r)| {
            (
                *id,
                match r.meta.get("title") {
                    Some(Value::Str(s)) => tokenize(s),
                    _ => vec![],
                },
            )
        })
        .collect();
    let avg = docs.values().map(|d| d.len()).sum::<usize>() as f64 / docs.len().max(1) as f64;
    let mut terms = tokenize(text);
    terms.sort();
    terms.dedup();
    let mut out = vec![];
    for (id, d) in &docs {
        let mut score = 0.0;
        for t in &terms {
            let tf = d.iter().filter(|x| *x == t).count() as f64;
            let df = docs.values().filter(|other| other.contains(t)).count() as f64;
            if tf > 0.0 {
                score += (1.0 + (docs.len() as f64 - df + 0.5) / (df + 0.5)).ln() * tf * 2.2
                    / (tf + 1.2 * (0.25 + 0.75 * d.len() as f64 / avg));
            }
        }
        if score > 0.0 && filter.is_none_or(|f| f.matches(&o[id].meta)) {
            out.push(Hit { id: *id, score });
        }
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(&b.id)));
    out
}
fn check_full_state(db: &Db, oracle: &Oracle, ctx: &str) {
    assert_eq!(
        &logical(db)["m"],
        oracle,
        "{ctx}: database and oracle differ"
    );
    assert_eq!(db.count("m", None), Ok(oracle.len()), "{ctx}");
    // structural invariant: the live rows of all segments plus the memtable are exactly the ids in `loc`
    let g = db.inner.read().unwrap();
    let c = &g.collections["m"];
    assert_eq!(
        c.segments.iter().map(SegHandle::live).sum::<usize>() + c.mem.len(),
        c.loc.len(),
        "{ctx}: a row is live twice or lost"
    );
}
#[derive(Default)]
struct ModelStats {
    ops: usize,
    exact: usize,
    approx: usize,
    approx_recall: f64,
    text: usize,
    restarts: usize,
    torn: usize,
    half_checkpoints: usize,
    raced: usize,
    stale: usize,
}
#[allow(clippy::map_entry)] // the model reads like the rule: a duplicate id is refused, a new one stored
fn model_test(metric: Metric, ops: usize, seed: u64, st: &mut ModelStats) {
    // tiny thresholds so that graphs, every plan, flushes and merges all happen on a few hundred rows
    let cfg = Config {
        flush_at: 40,
        flat_threshold: 12,
        exact_scan_limit: 8,
        max_segments: 3,
        m: 8,
        ef_construction: 48,
        ef_search: 48,
        ..Config::default()
    };
    let dim = 6;
    let mut rng = Rng::new(seed);
    let mut db = Db::new(cfg.clone());
    db.create_collection("m", test_schema(dim, metric)).unwrap();
    let mut oracle = Oracle::new();
    let vector = |rng: &mut Rng| -> Vec<f32> { (0..dim).map(|_| rng.gauss()).collect() };
    for step in 0..ops {
        st.ops += 1;
        let ctx = format!("{} seed {seed} step {step}", metric.name());
        let id = rng.below(500) as u64;
        let filter = rng.chance(0.5).then(|| random_filter(&mut rng, 1));
        match rng.below(100) {
            0..=29 => {
                let (v, meta) = (vector(&mut rng), random_meta(&mut rng));
                let r = db.insert("m", id, &v, meta.clone());
                if oracle.contains_key(&id) {
                    assert_eq!(r, Err(DbError::DuplicateId(id)), "{ctx}");
                } else {
                    r.unwrap();
                    oracle.insert(
                        id,
                        Record {
                            vector: metric.prepare(&v, dim).unwrap(),
                            meta,
                        },
                    );
                }
            }
            30..=44 => {
                let (v, meta) = (vector(&mut rng), random_meta(&mut rng));
                db.upsert("m", id, &v, meta.clone()).unwrap();
                oracle.insert(
                    id,
                    Record {
                        vector: metric.prepare(&v, dim).unwrap(),
                        meta,
                    },
                );
            }
            45..=54 => assert_eq!(
                db.delete("m", id),
                Ok(oracle.remove(&id).is_some()),
                "{ctx}"
            ),
            55..=57 => assert_eq!(db.get("m", id).unwrap().as_ref(), oracle.get(&id), "{ctx}"),
            58..=60 => {
                let want = oracle
                    .values()
                    .filter(|r| filter.as_ref().is_none_or(|f| f.matches(&r.meta)))
                    .count();
                assert_eq!(
                    db.count("m", filter.as_ref()),
                    Ok(want),
                    "{ctx}: count {filter:?}"
                );
            }
            61..=84 => {
                let (q, k) = (vector(&mut rng), 1 + rng.below(8));
                let exact = rng.chance(0.4);
                let mut b = Query::builder().vector(&q).top_k(k).exact(exact);
                if let Some(f) = &filter {
                    b = b.filter(f.clone());
                }
                let want = oracle_vector(&oracle, metric, &q, filter.as_ref(), k);
                // sometimes cut at the distance of a middle result
                let threshold = (rng.chance(0.2) && !want.is_empty())
                    .then(|| want[want.len() / 2].score as f32);
                if let Some(t) = threshold {
                    b = b.max_distance(t);
                }
                let got = db.search("m", &b.build().unwrap()).unwrap();
                let want: Vec<Hit> = want
                    .into_iter()
                    .filter(|h| threshold.is_none_or(|t| h.score as f32 <= t))
                    .collect();
                if exact {
                    st.exact += 1;
                    assert_eq!(got, want, "{ctx}: exact search, filter {filter:?}");
                } else {
                    // approximate: every hit is live, matching and exactly scored; the list is sorted, unique and never short
                    let all = oracle_vector(&oracle, metric, &q, filter.as_ref(), usize::MAX);
                    let truth: BTreeMap<u64, f64> = all.iter().map(|h| (h.id, h.score)).collect();
                    assert!(
                        got.iter().all(|h| truth.get(&h.id) == Some(&h.score)),
                        "{ctx}: dead, non-matching or mis-scored hit"
                    );
                    assert!(
                        got.windows(2)
                            .all(|w| (w[0].score, w[0].id) < (w[1].score, w[1].id)),
                        "{ctx}: unsorted or duplicated"
                    );
                    assert!(
                        got.len() <= k && (threshold.is_some() || got.len() == k.min(all.len())),
                        "{ctx}: short answer"
                    );
                    if !want.is_empty() {
                        st.approx += 1;
                        st.approx_recall += want
                            .iter()
                            .filter(|w| got.iter().any(|g| g.id == w.id))
                            .count() as f64
                            / want.len() as f64;
                    }
                }
            }
            85..=89 => {
                st.text += 1;
                let text = format!(
                    "{} {}",
                    VOCAB[rng.below(VOCAB.len())],
                    VOCAB[rng.below(VOCAB.len())]
                );
                let all = oracle_bm25(&oracle, &text, filter.as_ref());
                let mut b = Query::builder().text(&text).top_k(7);
                if let Some(f) = &filter {
                    b = b.filter(f.clone());
                }
                let got = db.search("m", &b.build().unwrap()).unwrap();
                assert_eq!(got.len(), all.len().min(7), "{ctx}: bm25 length");
                for (g, w) in got.iter().zip(&all) {
                    assert!(
                        g.id == w.id && (g.score - w.score).abs() < 1e-9,
                        "{ctx}: bm25 {g:?} vs {w:?}"
                    );
                }
                // hybrid with an exact dense leg equals rank fusion of the two oracle rankings
                let q = vector(&mut rng);
                let mut b = Query::builder().text(&text).vector(&q).top_k(7).exact(true);
                if let Some(f) = &filter {
                    b = b.filter(f.clone());
                }
                let dense = oracle_vector(&oracle, metric, &q, filter.as_ref(), 50)
                    .iter()
                    .map(|h| h.id)
                    .collect();
                let lexical = all.iter().take(50).map(|h| h.id).collect();
                assert_eq!(
                    db.search("m", &b.build().unwrap()).unwrap(),
                    rrf(&[dense, lexical], 7),
                    "{ctx}: hybrid"
                );
            }
            90..=91 => {
                db.flush("m").unwrap();
            }
            92..=93 => {
                // compaction raced by writes: plan, then change rows while "the background thread builds"
                if let Some(plan) = db.plan_compaction("m", true).unwrap() {
                    let second = db.plan_compaction("m", true).unwrap().unwrap();
                    let victims: Vec<u64> = plan
                        .inputs
                        .iter()
                        .flat_map(|h| {
                            (0..h.seg.len())
                                .filter(|&r| !h.dead.get(r))
                                .map(|r| h.seg.ids[r])
                        })
                        .step_by(7)
                        .collect();
                    let job = build_compaction(plan, &cfg);
                    for (i, v) in victims.into_iter().enumerate() {
                        if i % 2 == 0 {
                            db.delete("m", v).unwrap();
                            oracle.remove(&v);
                        } else {
                            let (x, meta) = (vector(&mut rng), random_meta(&mut rng));
                            db.upsert("m", v, &x, meta.clone()).unwrap();
                            oracle.insert(
                                v,
                                Record {
                                    vector: metric.prepare(&x, dim).unwrap(),
                                    meta,
                                },
                            );
                        }
                    }
                    // the writes above can trigger automatic compaction, which makes this job stale; both outcomes must be safe
                    if db.commit_compaction(job).unwrap() {
                        st.raced += 1;
                        // the second job read the same inputs, which no longer exist: it must change nothing
                        assert!(
                            !db.commit_compaction(build_compaction(second, &cfg))
                                .unwrap(),
                            "{ctx}: stale job accepted"
                        );
                        st.stale += 1;
                    }
                    check_full_state(&db, &oracle, &ctx);
                }
            }
            94..=95 => db.checkpoint().unwrap(),
            96..=97 => {
                db = Db::open(db.into_disk(), cfg.clone()).unwrap();
                st.restarts += 1;
                check_full_state(&db, &oracle, &ctx);
            }
            98 => {
                db.arm_crash(CrashPoint::TornAppend(rng.below(60)));
                let v = vector(&mut rng);
                assert_eq!(
                    db.upsert("m", id, &v, Meta::new()),
                    Err(DbError::Crashed),
                    "{ctx}"
                );
                assert_eq!(
                    db.get("m", id),
                    Err(DbError::Crashed),
                    "a crashed handle answers nothing"
                );
                db = Db::open(db.into_disk(), cfg.clone()).unwrap();
                st.torn += 1;
                check_full_state(&db, &oracle, &ctx); // the unacknowledged write is absent
            }
            _ => {
                db.arm_crash(CrashPoint::AfterSnapshotBeforeTruncate);
                assert_eq!(db.checkpoint(), Err(DbError::Crashed), "{ctx}");
                db = Db::open(db.into_disk(), cfg.clone()).unwrap();
                st.half_checkpoints += 1;
                check_full_state(&db, &oracle, &ctx);
            }
        }
    }
    check_full_state(&db, &oracle, "end of model run");
}

/// The model test for three metrics, 1000 operations each, and the totals the run must reach. Prints the summary line.
pub fn model_tests() {
    let mut st = ModelStats::default();
    for (i, metric) in [Metric::L2, Metric::Cosine, Metric::Dot]
        .into_iter()
        .enumerate()
    {
        model_test(metric, 1000, 0x877 + i as u64, &mut st);
    }
    let recall = st.approx_recall / st.approx.max(1) as f64;
    println!(
        "model test: {} ops; {} exact and {} approximate vector queries (mean recall {recall:.3}), {} text + hybrid checks; {} restarts, {} torn appends, {} half checkpoints, {} raced compactions ({} stale jobs rejected)",
        st.ops,
        st.exact,
        st.approx,
        st.text,
        st.restarts,
        st.torn,
        st.half_checkpoints,
        st.raced,
        st.stale
    );
    assert_eq!(st.ops, 3000);
    assert!(recall > 0.95, "approximate recall {recall}");
    assert!(
        st.restarts > 20 && st.torn > 10 && st.half_checkpoints > 10 && st.raced > 10,
        "the random mix must reach every crash and race path"
    );
}
