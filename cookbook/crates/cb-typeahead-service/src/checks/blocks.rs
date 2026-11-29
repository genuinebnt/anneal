//! Section 1, the building blocks one by one: folding, edit distance, the LRU, the histogram, and four bugs that once
//! got through (each check failed before its fix).

use std::io::Write;
use std::sync::Arc;

use crate::checks::generate::{check, ids};
use crate::clock::{Clock, Histogram, ManualClock};
use crate::engine::{Engine, StoreKind};
use crate::index::{Index, oracle};
use crate::lru::Lru;
use crate::terms::{HALF_LIFE, Op, score_at};
use crate::text::{normalize, osa};

/// Section 1: the building blocks, and four regressions.
pub fn building_blocks(out: &mut dyn Write) {
    // ---- 1. building blocks
    say!(out, "\n[1] building blocks");
    check(
        out,
        "normalize folds case, accents, combining marks and spaces",
        normalize("  CAFÉ  Crème ") == "cafe creme"
            && normalize("cafe\u{301}") == "cafe"
            && normalize("Straße Ångström Łódź") == "strasse angstrom lodz",
    );
    let cs = |s: &str| s.chars().collect::<Vec<_>>();
    check(
        out,
        "osa distances (swap counts as 1)",
        osa(&cs("rsut"), &cs("rust")) == 1
            && osa(&cs("kitten"), &cs("sitting")) == 3
            && osa(&cs(""), &cs("abc")) == 3
            && osa(&cs("ab"), &cs("ba")) == 1,
    );
    let mut lru = Lru::new(2);
    let h = Arc::new(Vec::new());
    lru.put(("a".into(), 1), h.clone());
    lru.put(("b".into(), 1), h.clone());
    lru.get(&("a".into(), 1));
    lru.put(("c".into(), 1), h.clone());
    check(
        out,
        "LRU evicts the least recently used entry",
        lru.get(&("b".into(), 1)).is_none()
            && lru.get(&("a".into(), 1)).is_some()
            && lru.get(&("c".into(), 1)).is_some()
            && lru.len() == 2,
    );
    let hist = Histogram::new();
    for v in 1..=10_000u64 {
        hist.record(v);
    }
    check(
        out,
        "histogram quantiles within 12.5%",
        (4375..=5625).contains(&hist.quantile(0.5)) && hist.quantile(0.99) >= 8660,
    );

    // each of these failed before the matching fix
    check(
        out,
        "normalize is idempotent for every char, drops control chars and the dot of a capital dotted I",
        normalize("\u{130}stanbul") == "istanbul"
            && normalize("a\u{1}b") == "ab"
            && ('\0'..=char::MAX).all(|c| {
                let once = normalize(&format!("a{c}b"));
                normalize(&once) == once
            }),
    );
    // One batch that moves two terms of one list. Re-ranking after the whole batch binary-searches an unsorted list.
    let add = |l: &[(&str, u32)]| Op::Add(l.iter().map(|(t, c)| (t.to_string(), *c)).collect());
    let mut idx = Index::new();
    idx.apply(&add(&[("za", 100), ("zb", 90), ("zc", 80), ("zd", 70)]), 0);
    idx.apply(&add(&[("ze", 95), ("zc", 1000)]), 0);
    check(
        out,
        "a batch that moves several terms keeps every trie list sorted",
        ["", "z"]
            .iter()
            .all(|q| ids(&idx.search(q, 20)) == oracle(&idx.terms, q, 20)),
    );
    // 2000 half-lives (83 days of uptime): 2^2000 does not fit in an f64.
    let late = Arc::new(ManualClock::new(2_000 * HALF_LIFE as u64));
    let old = Engine::new(
        StoreKind::RwLock,
        late.clone(),
        8,
        vec![("aa".into(), 1), ("ab".into(), 5), ("ac".into(), 0)],
    );
    old.apply(Op::Event("aa".into()));
    let shown: Vec<(String, f64)> = old
        .suggest("a", 3)
        .hits
        .iter()
        .map(|h| (h.term.clone(), score_at(h.weight, late.now())))
        .collect();
    check(
        out,
        "popularity stays finite and ordered after 2000 half-lives",
        shown.iter().map(|s| s.0.as_str()).collect::<Vec<_>>() == ["ab", "aa", "ac"]
            && (shown[0].1 - 5.0).abs() < 1e-6
            && (shown[1].1 - 2.0).abs() < 1e-6
            && shown[2].1 == 0.0,
    );

    // The late reader of a snapshot store, replayed step by step: search, then a write, then the store of the answer.
    let racy = Engine::new(
        StoreKind::Snapshot,
        Arc::new(ManualClock::new(0)),
        8,
        vec![("aa".into(), 5), ("ab".into(), 1)],
    );
    let (old_epoch, old_hits) = racy.store.with(|i| (i.epoch, Arc::new(i.search("a", 5))));
    racy.apply(Op::Add(vec![("ac".into(), 9)]));
    racy.remember(("a".into(), 5), old_hits, old_epoch);
    let after = racy.suggest("a", 5);
    check(
        out,
        "an answer computed before a write is not stored after it",
        !after.cached && ids(&after.hits) == racy.oracle_now("a", 5),
    );
}
