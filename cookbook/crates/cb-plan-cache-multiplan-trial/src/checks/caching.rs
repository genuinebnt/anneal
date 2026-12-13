//! Sections 1 to 3: fingerprints, cached plans against fresh optimisation on 300 random queries, and scripted
//! invalidation that must hit exactly the entries that depend on what changed.

use crate::cache::Cache;
use crate::catalog::{Db, Rng, Sample, T, U, gen_db};
use crate::optimizer::{Access, execute, optimise};
use crate::query::{Pred, Query, fingerprint, sql};

pub(super) fn random_query(r: &mut Rng, join_chance: f64) -> Query {
    let mut preds = vec![];
    let ncols = 1 + r.below(2) as usize;
    for c in [0usize, 1, 2].iter().take(3).filter(|_| true) {
        if preds.len() < ncols && r.unit() < 0.7 {
            let (dom, wmax) = [(10_000.0, 10_000.0), (1000.0, 1000.0), (100.0, 100.0)][*c];
            let width = if r.unit() < 0.3 {
                0.0
            } else {
                r.log_uniform(1.0, wmax)
            };
            let lo = r.below((dom - width) as u64) as i64;
            preds.push(Pred {
                c: *c,
                lo,
                hi: lo + width as i64,
            });
        }
    }
    if preds.is_empty() {
        preds.push(Pred {
            c: 1,
            lo: 5,
            hi: 5 + r.below(100) as i64,
        });
    }
    Query {
        preds,
        join: r.unit() < join_chance,
        hints: vec![],
    }
}

pub fn section_fingerprints() {
    println!("== 1. normalisation: fingerprints ==");
    let fp = |s: &str| fingerprint(s);
    let base = fp("SELECT count(*) FROM t WHERE a >= 10 AND b = 5");
    println!("  {base}");
    assert_eq!(
        base,
        fp("select  count(*) from t where b = 99 and a >= 3"),
        "literals and conjunct order must not matter"
    );
    assert_ne!(
        base,
        fp("SELECT count(*) FROM t WHERE a > 10 AND b = 5"),
        "different operator = different statement"
    );
    assert_ne!(
        base,
        fp("SELECT count(*) FROM t WHERE a >= 10 AND c = 5"),
        "different column = different statement"
    );
    assert_eq!(
        fp("SELECT count(*) FROM t WHERE a IN (1, 2, 3)"),
        fp("SELECT count(*) FROM t WHERE a IN (7)"),
        "IN lists of different length share a plan"
    );
    assert_ne!(
        base,
        fp("SELECT /*+ SEQ */ count(*) FROM t WHERE a >= 10 AND b = 5"),
        "a hint selects a different plan"
    );
    let q1 = Query {
        preds: vec![
            Pred {
                c: 0,
                lo: 10,
                hi: 20,
            },
            Pred { c: 1, lo: 5, hi: 5 },
        ],
        join: false,
        hints: vec![],
    };
    let q2 = Query {
        preds: vec![
            Pred {
                c: 1,
                lo: 77,
                hi: 77,
            },
            Pred {
                c: 0,
                lo: 1,
                hi: 400,
            },
        ],
        join: false,
        hints: vec![],
    };
    assert_eq!(fingerprint(&sql(&q1)), fingerprint(&sql(&q2)));
    println!(
        "  literal / conjunct-order / whitespace variants collapse to one fingerprint; operators, columns and hints do not"
    );
}

pub fn section_cache_correctness() {
    let db = &gen_db(765);
    println!("\n== 2. cached plans vs fresh optimisation: 300 random queries (30% joins) ==");
    let mut r = Rng::new(765);
    let mut cache = Cache::default();
    let (mut w_cached, mut w_fresh) = (0.0, 0.0);
    for _ in 0..300 {
        let q = random_query(&mut r, 0.3);
        let (plan, _) = cache.get_plan(db, &q);
        let (c1, w1) = execute(db, &q, plan);
        let (c2, w2) = execute(db, &q, optimise(db, &q).0);
        assert_eq!(
            c1,
            c2,
            "cached plan returned a different answer for {}",
            sql(&q)
        );
        w_cached += w1;
        w_fresh += w2;
    }
    println!(
        "  hits {}, misses {} (distinct fingerprints), invalidations {}",
        cache.st.hits, cache.st.misses, cache.st.invalidated
    );
    println!(
        "  executed work: cached (plan sniffed from first literals) {w_cached:.0}, fresh per query {w_fresh:.0} (cache costs {:+.1}% execution, saves 300 - {} optimiser runs)",
        (w_cached / w_fresh - 1.0) * 100.0,
        cache.st.misses
    );
    assert!(cache.st.hits > 200 && cache.st.invalidated == 0);
}

pub fn section_invalidation() {
    println!("\n== 3. scripted invalidation: exactly the dependent entries ==");
    let mut db = gen_db(3);
    let mut cache = Cache::default();
    let qt = Query {
        preds: vec![Pred {
            c: 0,
            lo: 100,
            hi: 200,
        }],
        join: false,
        hints: vec![],
    };
    let qj = Query {
        preds: vec![Pred { c: 1, lo: 5, hi: 5 }],
        join: true,
        hints: vec![],
    };
    let step = |name: &str, db: &Db, cache: &mut Cache, expect_t_hit: bool, expect_j_hit: bool| {
        let a = cache.get_plan(db, &qt).1;
        let b = cache.get_plan(db, &qj).1;
        println!(
            "  {name:<44} T-only query {}, join query {}",
            if a { "hit " } else { "MISS" },
            if b { "hit " } else { "MISS" }
        );
        assert_eq!((a, b), (expect_t_hit, expect_j_hit), "scenario {name}");
    };
    step("cold cache", &db, &mut cache, false, false);
    step("repeat", &db, &mut cache, true, true);
    db.analyze(U, Sample::Good);
    step(
        "ANALYZE u (only the join reads u)",
        &db,
        &mut cache,
        true,
        false,
    );
    db.analyze(T, Sample::Good);
    step("ANALYZE t (both read t)", &db, &mut cache, false, false);
    db.create_index(U, 2);
    step(
        "CREATE INDEX on u (only the join reads u)",
        &db,
        &mut cache,
        true,
        false,
    );
    db.drop_index(T, 0);
    step(
        "DROP INDEX t(a) (both read t)",
        &db,
        &mut cache,
        false,
        false,
    );
    db.create_index(T, 0);
    step("CREATE INDEX t(a)", &db, &mut cache, false, false);
    step("repeat", &db, &mut cache, true, true);
    // the cached entry survives nothing else: a dropped index must never be used by a stale plan
    db.drop_index(T, 0);
    let (plan, hit) = cache.get_plan(&db, &qt);
    assert!(
        !hit && plan.access == Access::Seq || plan.access != Access::Idx(0),
        "a plan must not use a dropped index"
    );
    println!(
        "  plan after dropping t(a): {:?} (re-optimised, no stale index)",
        plan.access
    );
}
