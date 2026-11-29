//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all and prints
//! what they found. Each panics with a clear message when something is wrong.

use std::collections::BTreeSet;

use crate::codec::{STALE, decode_chunk, encode_chunk};
use crate::corpus::Rng;
use crate::disk::EngineError;
use crate::engine::Engine;
use crate::matchers::{Matcher, Op, Regex, labels};
use crate::postings::{difference, intersect, intersect_counted, union};
use crate::query::{Agg, downsample, eval_at};
pub use workload::WorkloadStats;
use workload::run_workload;

mod oracle; // the brute-force reference the workloads compare against
mod workload; // random operation sequences with crashes

/// The seed of the generator the binary threads through [`postings`] and [`chunk_codec`].
pub const SEED: u64 = 0x7511_E5E7_0861;
/// How many random workloads [`workloads`] runs.
pub const WORKLOADS: u64 = 2000;
/// How many random list pairs [`postings`] checks.
pub const POSTINGS_PAIRS: usize = 2000;

/// The anchored regex and the matcher rule that an absent label has the value "".
pub fn regex_and_matchers() {
    let re = |p: &str, s: &str| Regex::new(p).unwrap().is_match(s);
    assert!(
        re("h.", "h1")
            && !re("h.", "h12")
            && re("h.*", "h12")
            && re("a|b", "b")
            && !re("a|b", "ab")
    );
    assert!(
        re("", "")
            && !re("", "x")
            && re("a|", "")
            && re("d?c?", "")
            && re("d?c?", "dc")
            && !re("d?c?", "cd")
    );
    assert!(re("a+b", "aaab") && !re("a+b", "b") && re(r"a\.b", "a.b") && !re(r"a\.b", "axb"));
    assert!(Regex::new("(a)").is_err() && Regex::new("*a").is_err() && Regex::new("a**").is_err());
    let m = Matcher::new("dc", Op::Neq, "a").unwrap();
    assert!(
        m.matches("") && m.matches("b") && !m.matches("a"),
        "absent label matches !="
    );
}

/// Intersect, union and difference against `BTreeSet` on random pairs. Returns the number of pairs.
pub fn postings(rng: &mut Rng) -> usize {
    for _ in 0..POSTINGS_PAIRS {
        let gen_list = |rng: &mut Rng, max_len: u64| -> Vec<u32> {
            let s: BTreeSet<u32> = (0..rng.below(max_len))
                .map(|_| rng.below(300) as u32)
                .collect();
            s.into_iter().collect()
        };
        let (a, b) = (gen_list(rng, 40), gen_list(rng, 250));
        let (sa, sb): (BTreeSet<u32>, BTreeSet<u32>) =
            (a.iter().copied().collect(), b.iter().copied().collect());
        assert_eq!(
            intersect(&a, &b),
            sa.intersection(&sb).copied().collect::<Vec<_>>()
        );
        assert_eq!(
            intersect(&b, &a),
            sa.intersection(&sb).copied().collect::<Vec<_>>()
        );
        assert_eq!(union(&a, &b), sa.union(&sb).copied().collect::<Vec<_>>());
        assert_eq!(
            difference(&a, &b),
            sa.difference(&sb).copied().collect::<Vec<_>>()
        );
    }
    POSTINGS_PAIRS
}

/// One row of the galloping table: list sizes, probes the gallop made, and the steps a linear merge would take.
#[derive(Debug, Clone, Copy)]
pub struct GallopRow {
    pub small: usize,
    pub big: usize,
    pub probes: u64,
    pub linear: u64,
}

/// Galloping intersect against a linear merge, counted in probes (not time), on four skews.
pub fn gallop() -> Vec<GallopRow> {
    let mut rows = Vec::new();
    for (s, b) in [
        (10usize, 1_000_000usize),
        (1000, 1_000_000),
        (100_000, 1_000_000),
        (500_000, 1_000_000),
    ] {
        let big: Vec<u32> = (0..b as u32).collect();
        let small: Vec<u32> = (0..s as u32).map(|i| i * (b / s) as u32 + 1).collect();
        let mut probes = 0;
        let r = intersect_counted(&small, &big, &mut probes);
        assert_eq!(r, small);
        let linear = (s + b) as u64;
        rows.push(GallopRow {
            small: s,
            big: b,
            probes,
            linear,
        });
        if s == 10 {
            assert!(
                probes < 1000 && probes * 1000 < linear,
                "galloping must beat the merge by orders of magnitude on skew"
            );
        }
    }
    rows
}

/// Random chunks round trip; returns the encoded size of 1000 regular, constant samples.
pub fn chunk_codec(rng: &mut Rng) -> usize {
    for _ in 0..500 {
        let n = rng.below(60) as usize;
        let mut t = rng.range(-1000, 1000);
        let pts: Vec<(i64, u64)> = (0..n)
            .map(|_| {
                t += rng.range(1, 20);
                let v = match rng.below(5) {
                    0 => rng.next(),
                    1 => STALE,
                    _ => (rng.range(0, 50) as f64).to_bits(),
                };
                (t, v)
            })
            .collect();
        assert_eq!(decode_chunk(&encode_chunk(&pts)), Some(pts));
    }
    let regular: Vec<(i64, u64)> = (0..1000).map(|i| (i * 10, 42.0f64.to_bits())).collect();
    let bytes = encode_chunk(&regular).len();
    assert!(bytes < 2200);
    assert!(
        decode_chunk(&[5, 0]).is_none(),
        "truncated chunk is an error"
    );
    bytes
}

/// Counter-reset rate, staleness markers, a real NaN, and writes below the retention floor.
pub fn semantics() {
    let mut e = Engine::new(usize::MAX);
    let l = labels("reqs_total", &[("host", "h0")]);
    // counter that resets at t=30 (restart): 10 20 30 | 5 15
    for (t, v) in [(0, 10.0), (10, 20.0), (20, 30.0), (30, 5.0), (40, 15.0)] {
        e.write(&[(l.clone(), t, v)]).unwrap();
    }
    let ms = [Matcher::new("__name__", Op::Eq, "reqs_total").unwrap()];
    let raw = e.query_raw(&ms, 0, 100).remove(0).1;
    let rate = downsample(&raw, 0, 50, 50, Agg::Rate);
    // increases: 10 + 10 + 5 (reset: counts the new value from zero) + 10 = 35 over 40 time units
    assert_eq!(rate, vec![(0, 35.0 / 40.0)]);
    // staleness: the series disappears at t=50
    e.write_stale(&l, 50).unwrap();
    let raw = e.query_raw(&ms, 0, 100).remove(0).1;
    assert_eq!(eval_at(&raw, 45, 30), Some(15.0));
    assert_eq!(
        eval_at(&raw, 55, 30),
        None,
        "stale marker hides the series immediately, not after the lookback"
    );
    assert_eq!(eval_at(&raw, 100, 30), None);
    assert_eq!(
        downsample(&raw, 40, 60, 20, Agg::Last),
        vec![],
        "newest sample in the bucket is stale"
    );
    assert_eq!(
        downsample(&raw, 40, 60, 20, Agg::Count),
        vec![(40, 1.0)],
        "other aggregates just ignore the marker"
    );
    // a real NaN is NOT a stale marker
    e.write(&[(l.clone(), 60, f64::NAN)]).unwrap();
    let raw = e.query_raw(&ms, 0, 100).remove(0).1;
    assert!(eval_at(&raw, 61, 10).is_some_and(f64::is_nan));
    // rejected writes below the floor change nothing
    e.flush(100).unwrap();
    e.apply_retention(35);
    assert_eq!(
        e.write(&[(l.clone(), 10, 1.0)]),
        Err(EngineError::TooOld { ts: 10, floor: 35 })
    );
    let kept = e.query_raw(&ms, 0, 100).remove(0).1;
    assert!(kept.iter().all(|&(t, _)| t >= 35));
}

/// One line of the cardinality table: what was added, the series count, how many were new, and the index size.
#[derive(Debug, Clone)]
pub struct CardinalityStep {
    pub label: &'static str,
    pub series: usize,
    pub added: usize,
    pub index_entries: usize,
}

/// What [`cardinality`] measured.
#[derive(Debug, Clone)]
pub struct Cardinality {
    pub steps: Vec<CardinalityStep>,
    /// Distinct values per label, most first.
    pub per_label: Vec<(String, usize)>,
}

/// Series count multiplies across label dimensions; the series limit rejects new series but not new samples.
pub fn cardinality() -> Cardinality {
    let mut e = Engine::new(usize::MAX);
    let mut steps = Vec::new();
    let mut step = |e: &mut Engine, extra: Option<usize>, label: &'static str| {
        let before = e.series.len();
        for h in 0..20 {
            for r in 0..4 {
                for ep in 0..5 {
                    let (hs, rs, es) = (format!("host-{h}"), format!("r{r}"), format!("/api/{ep}"));
                    let mut tags = vec![
                        ("host", hs.as_str()),
                        ("region", rs.as_str()),
                        ("endpoint", es.as_str()),
                    ];
                    let us;
                    if let Some(u) = extra {
                        // 1 user id per series would be one series per request: the classic explosion
                        us = format!("user-{}", (h * 20 + r * 5 + ep) % u);
                        tags.push(("user_id", us.as_str()));
                    }
                    e.write(&[(labels("http_requests", &tags), 1, 1.0)])
                        .unwrap();
                }
            }
        }
        steps.push(CardinalityStep {
            label,
            series: e.series.len(),
            added: e.series.len() - before,
            index_entries: e.index_entries(),
        });
    };
    step(&mut e, None, "host(20) x region(4) x endpoint(5)");
    step(&mut e, Some(10), "+ user_id with 10 values");
    step(&mut e, Some(400), "+ user_id with 400 values");
    assert_eq!(e.cardinality_report()[0].0, "user_id");
    let mut limited = Engine::new(450);
    let mut rejected = 0;
    for u in 0..1000 {
        let us = format!("u{u}");
        if limited.write(&[(labels("m", &[("user", &us)]), 1, 1.0)])
            == Err(EngineError::SeriesLimit { limit: 450 })
        {
            rejected += 1;
        }
    }
    assert_eq!((limited.series.len(), rejected), (450, 550));
    // existing series still accept samples at the limit
    assert!(
        limited
            .write(&[(labels("m", &[("user", "u3")]), 2, 2.0)])
            .is_ok()
    );
    Cardinality {
        steps,
        per_label: e.cardinality_report(),
    }
}

/// A query over 2 of 20 daily blocks reads only those 2. Returns (blocks scanned, blocks seen).
pub fn block_pruning() -> (u64, u64) {
    let mut e = Engine::new(usize::MAX);
    let l = labels("cpu", &[("host", "h0")]);
    for day in 0..20 {
        for k in 0..10 {
            e.write(&[(l.clone(), day * 1000 + k, k as f64)]).unwrap();
        }
        e.flush((day + 1) * 1000).unwrap();
    }
    let ms = [Matcher::new("host", Op::Eq, "h0").unwrap()];
    let (s0, t0) = (e.stats.blocks_scanned, e.stats.blocks_total_seen);
    let got = e.query_raw(&ms, 5000, 6009);
    assert_eq!(got[0].1.len(), 20);
    let (scanned, total) = (e.stats.blocks_scanned - s0, e.stats.blocks_total_seen - t0);
    assert_eq!((scanned, total), (2, 20));
    (scanned, total)
}

/// What [`workloads`] saw: the operation counters and the out-of-order head writes absorbed.
#[derive(Debug)]
pub struct Workloads {
    pub stats: WorkloadStats,
    pub ooo: u64,
}

/// [`WORKLOADS`] random workloads against the brute-force oracle, with every crash kind exercised.
pub fn workloads() -> Workloads {
    let mut st = WorkloadStats::default();
    let mut ooo = 0;
    for seed in 0..WORKLOADS {
        run_workload(seed, &mut st, &mut ooo);
    }
    assert!(
        st.torn > 300
            && st.clean_crashes > 300
            && st.flush_crashes > 300
            && st.compact_crashes > 300,
        "every crash kind must be exercised"
    );
    assert!(st.checks > 5000 && ooo > 1000);
    Workloads { stats: st, ooo }
}
