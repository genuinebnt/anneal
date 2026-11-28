//! Sections 2 and 3. First the engine against a brute-force oracle: 5000 random terms, 2000 random queries, every
//! answer equal (ids, kinds, distances and order), cold and then from the cache. Then cache invalidation: random
//! writes between queries on hot cached prefixes, and never a stale answer.

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Instant;

use crate::checks::generate::{Rng, check, gen_query, gen_terms, ids, mutate};
use crate::clock::ManualClock;
use crate::engine::{Engine, StoreKind};
use crate::index::oracle;
use crate::terms::{Op, Terms};
use crate::text::Kind;

/// What section 2 builds and the later sections go on using: the random generator (its state carries over, so the
/// whole run is one seeded sequence), the 5000 seed terms, the clock, the engine and a copy of its terms.
pub struct Corpus {
    pub(crate) rng: Rng,
    pub(crate) seed: Vec<(String, u32)>,
    pub(crate) clock: Arc<ManualClock>,
    pub(crate) engine: Engine,
    pub(crate) terms: Terms,
}

/// Section 2: builds the corpus and compares the engine with the brute-force oracle on 2000 queries, each asked twice
/// (the second answer must come from the cache).
pub fn oracle_equality(out: &mut dyn Write) -> Corpus {
    // ---- 2. exact equality with a brute-force oracle
    say!(
        out,
        "\n[2] 5000 random terms, 2000 random queries: engine == brute-force oracle (cold cache, then warm cache)"
    );
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let seed = gen_terms(&mut rng, 5000);
    let clock = Arc::new(ManualClock::new(1_000));
    let engine = Engine::new(StoreKind::RwLock, clock.clone(), 512, seed.clone());
    for _ in 0..3000 {
        clock.advance(rng.below(40) as u64);
        let t = &seed[rng.below(seed.len())].0;
        engine.apply(Op::Event(t.clone()));
    }
    check(
        out,
        "5000 distinct normalized terms indexed",
        engine.term_count() == 5000,
    );
    let terms = engine.terms_clone();
    let queries: Vec<(String, usize)> = (0..2000)
        .map(|_| (gen_query(&mut rng, &terms), 1 + rng.below(20)))
        .collect();
    let (mut with_typo, mut with_infix, mut non_ascii, mut empty, mut compared) =
        (0, 0, 0, 0, 0usize);
    let t0 = Instant::now();
    for (q, limit) in &queries {
        let want = oracle(&terms, q, *limit);
        let cold = engine.suggest(q, *limit);
        assert_eq!(ids(&cold.hits), want, "query {q:?} limit {limit}");
        let warm = engine.suggest(q, *limit);
        assert_eq!(ids(&warm.hits), want, "warm query {q:?}");
        assert!(
            warm.cached,
            "the same query again must come from the cache: {q:?}"
        );
        with_typo += want.iter().any(|h| h.1 == Kind::Typo) as usize;
        with_infix += want.iter().any(|h| h.1 == Kind::Infix) as usize;
        non_ascii += (!q.is_ascii()) as usize;
        empty += want.is_empty() as usize;
        compared += want.len();
    }
    say!(
        out,
        "  2000 queries compared in {:?}: {with_typo} had typo matches, {with_infix} infix matches, {non_ascii} non-ASCII queries, {empty} empty results, {compared} hits compared",
        t0.elapsed()
    );
    check(
        out,
        "engine equals the oracle on all 2000 queries (ids, kinds, distances, order)",
        true,
    );
    check(
        out,
        "the test is not vacuous: typo, infix and non-ASCII cases all occurred",
        with_typo >= 50 && with_infix >= 50 && non_ascii >= 100 && compared > 5000,
    );
    let st = &engine.stats;
    say!(
        out,
        "  cache: hits={} misses={} (second run of every query should hit unless evicted)",
        st.hits.load(SeqCst),
        st.misses.load(SeqCst)
    );
    check(
        out,
        "warm lookups hit the LRU",
        st.hits.load(SeqCst) >= 1500,
    );
    Corpus {
        rng,
        seed,
        clock,
        engine,
        terms,
    }
}

/// Section 3: 400 random events, each followed by queries on 40 hot cached prefixes. No answer may be stale, and
/// entries the events cannot affect must keep their hits.
pub fn cache_invalidation(out: &mut dyn Write, corpus: &mut Corpus) {
    let Corpus {
        rng,
        seed,
        clock,
        engine,
        terms,
    } = corpus;
    let st = &engine.stats;
    // ---- 3. cache invalidation correctness under random updates
    say!(
        out,
        "\n[3] cache invalidation: 400 random events interleaved with queries on 40 hot (cached) prefixes"
    );
    let mut hot: Vec<String> = Vec::new();
    for i in 0..40usize {
        let stem: String = terms.list[rng.below(5000)]
            .norm
            .chars()
            .take(if i % 8 == 7 { 4 } else { 1 + i % 3 })
            .collect();
        hot.push(if i % 8 == 7 { mutate(rng, &stem) } else { stem });
    }
    for q in &hot {
        engine.suggest(q, 10);
    }
    let (inv0, hits0) = (st.invalidated.load(SeqCst), st.hits.load(SeqCst));
    for _ in 0..400 {
        clock.advance(1 + rng.below(500) as u64);
        let target = if rng.below(2) == 0 {
            // pick a term the hot query actually matches, so the change MUST invalidate that entry
            let q = &hot[rng.below(hot.len())];
            engine
                .suggest(q, 10)
                .hits
                .first()
                .map(|h| h.term.clone())
                .unwrap_or_else(|| seed[0].0.clone())
        } else {
            seed[rng.below(seed.len())].0.clone()
        };
        engine.apply(Op::Event(target));
        for _ in 0..3 {
            let q = &hot[rng.below(hot.len())];
            let got = engine.suggest(q, 10);
            assert_eq!(
                ids(&got.hits),
                engine.oracle_now(q, 10),
                "stale or wrong answer for {q:?} (cached={})",
                got.cached
            );
        }
    }
    say!(
        out,
        "  entries invalidated: {}, extra cache hits during the run: {}",
        st.invalidated.load(SeqCst) - inv0,
        st.hits.load(SeqCst) - hits0
    );
    check(
        out,
        "no stale answer in 1200 post-update queries; invalidation happened and unrelated entries survived",
        st.invalidated.load(SeqCst) - inv0 > 50 && st.hits.load(SeqCst) - hits0 > 100,
    );
}
