//! Section 4: plan baselines. A biased ANALYZE makes some new plans worse; comparing each new plan with the previous
//! one on its first run, and keeping the cheaper, must never cost more than the plain cache.

use std::collections::HashMap;

use crate::cache::Cache;
use crate::catalog::{Rng, Sample, T, gen_db};
use crate::optimizer::{Plan, execute, optimise};
use crate::query::{Pred, Query, fingerprint, sql};

/// A query template: draws the literals of one statement shape.
type Template = Box<dyn Fn(&mut Rng) -> Query>;

#[derive(PartialEq, Clone, Copy)]
enum Policy {
    Fresh,
    Cache,
    CacheBaseline,
}

const PLAN_COST: f64 = 50.0; // optimiser work charged per optimisation

pub fn section_baselines() {
    println!(
        "\n== 4. plan baselines: ANALYZE from a biased sample at query 100, from a good sample at query 200 (300 queries, 6 templates) =="
    );
    let templates: Vec<Template> = vec![
        Box::new(|r| {
            let x = 2000 + r.below(6000) as i64;
            Query {
                preds: vec![Pred {
                    c: 0,
                    lo: x,
                    hi: 10_000,
                }],
                join: false,
                hints: vec![],
            }
        }),
        Box::new(|r| {
            let x = 2000 + r.below(6000) as i64;
            Query {
                preds: vec![
                    Pred {
                        c: 0,
                        lo: x,
                        hi: 10_000,
                    },
                    Pred {
                        c: 2,
                        lo: 0,
                        hi: 60,
                    },
                ],
                join: false,
                hints: vec![],
            }
        }),
        Box::new(|r| {
            let x = r.below(1000) as i64;
            Query {
                preds: vec![Pred { c: 1, lo: x, hi: x }],
                join: false,
                hints: vec![],
            }
        }),
        Box::new(|r| {
            let x = r.below(900) as i64;
            Query {
                preds: vec![Pred {
                    c: 1,
                    lo: x,
                    hi: x + 80,
                }],
                join: false,
                hints: vec![],
            }
        }),
        Box::new(|r| {
            let x = 3000 + r.below(5000) as i64;
            Query {
                preds: vec![Pred {
                    c: 0,
                    lo: x,
                    hi: 10_000,
                }],
                join: true,
                hints: vec![],
            }
        }),
        Box::new(|r| {
            let x = r.below(1000) as i64;
            Query {
                preds: vec![Pred {
                    c: 1,
                    lo: x,
                    hi: x + 3,
                }],
                join: true,
                hints: vec![],
            }
        }),
    ];
    let mut results: Vec<(Vec<u64>, f64, usize, usize)> = vec![];
    for pol in [Policy::Fresh, Policy::Cache, Policy::CacheBaseline] {
        let mut db = gen_db(4);
        let mut r = Rng::new(44);
        let mut cache = Cache::default();
        let mut baseline: HashMap<String, Plan> = HashMap::new(); // previous plan per fingerprint
        let (mut answers, mut work, mut rollbacks, mut window) = (vec![], 0.0, 0, 0.0);
        for i in 0..300 {
            if i == 100 {
                db.analyze(T, Sample::Bad);
            }
            if i == 200 {
                db.analyze(T, Sample::Good);
            }
            let q = templates[i % templates.len()](&mut r);
            let fp = fingerprint(&sql(&q));
            let before = work;
            let (count, w) = match pol {
                Policy::Fresh => {
                    work += PLAN_COST;
                    execute(&db, &q, optimise(&db, &q).0)
                }
                Policy::Cache => {
                    let (p, hit) = cache.get_plan(&db, &q);
                    if !hit {
                        work += PLAN_COST;
                    }
                    execute(&db, &q, p)
                }
                Policy::CacheBaseline => {
                    let old = cache.map.get(&fp).map(|e| e.plan);
                    let (p, hit) = cache.get_plan(&db, &q);
                    if !hit {
                        work += PLAN_COST;
                    }
                    match (hit, baseline.get(&fp).copied().or(old)) {
                        (false, Some(prev)) if prev != p => {
                            // first execution of a NEW plan: run it and the baseline on the same literals, keep the cheaper (runtime comparison)
                            let (cn, wn) = execute(&db, &q, p);
                            let (co, wo) = execute(&db, &q, prev);
                            assert_eq!(cn, co);
                            work += wn.max(wo); // the costlier of the two runs is pure overhead; the cheaper one is charged below as the answer
                            let winner = if wo < wn {
                                rollbacks += 1;
                                prev
                            } else {
                                p
                            };
                            cache.map.get_mut(&fp).unwrap().plan = winner;
                            baseline.insert(fp.clone(), winner);
                            (cn, wn.min(wo))
                        }
                        _ => {
                            baseline.entry(fp.clone()).or_insert(p);
                            execute(&db, &q, p)
                        }
                    }
                }
            };
            work += w;
            answers.push(count);
            if (100..200).contains(&i) {
                window += work - before;
            }
        }
        results.push((answers, work, rollbacks, window as usize));
    }
    let names = [
        "fresh optimisation per query",
        "plan cache",
        "plan cache + baseline comparison",
    ];
    println!(
        "  {:<36} {:>14} {:>22} {:>10}",
        "policy", "total work", "work during bad stats", "rollbacks"
    );
    for (n, (_, w, rb, win)) in names.iter().zip(&results) {
        println!("  {n:<36} {w:>14.0} {win:>22} {rb:>10}");
    }
    assert!(
        results[0].0 == results[1].0 && results[1].0 == results[2].0,
        "answers differ between policies"
    );
    assert!(
        results[2].3 <= results[1].3,
        "baselines must not cost more than the plain cache during the bad-statistics window"
    );
    assert!(
        results[2].1 <= results[1].1,
        "baselines must not cost more overall"
    );
    assert!(
        results[2].2 >= 1,
        "at least one regression must have been rolled back"
    );
}
