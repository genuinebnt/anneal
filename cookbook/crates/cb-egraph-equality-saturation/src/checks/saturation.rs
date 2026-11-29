//! Checks 4 and 5: the best cost on a finite rule set does not depend on rule order, and 2000 random terms keep
//! their meaning through saturation and extraction.

use std::fmt::Write as _;

use crate::checks::{Rng, gen_term};
use crate::extract::{cost_weighted, extract, optimise, term_cost};
use crate::rules::{finite_rules, full_rules};
use crate::saturate::{Limits, Stop};

pub fn test_order_independence() -> String {
    let mut report = String::new();
    let mut rng = Rng(0x00ab_cdef_0123);
    let lim = Limits {
        iters: 12,
        nodes: 1500,
        match_limit: usize::MAX >> 8,
        backoff: false,
    };
    let (mut compared, mut skipped) = (0, 0);
    for _ in 0..150 {
        let depth = 2 + rng.below(2) as u32;
        let t = gen_term(&mut rng, depth);
        let mut costs = vec![];
        for variant in 0..3 {
            let mut rules = finite_rules();
            match variant {
                0 => {}
                1 => rules.reverse(),
                _ => {
                    for k in (1..rules.len()).rev() {
                        let j = rng.below(k as u64 + 1) as usize;
                        rules.swap(k, j);
                    }
                }
            }
            let (_, rep, eg, root) = optimise(&t, &rules, &lim, &cost_weighted);
            if rep.stop == Stop::Saturated {
                costs.push(extract(&eg, root, &cost_weighted).0);
            }
        }
        if costs.len() == 3 {
            assert!(
                costs.iter().all(|&c| c == costs[0]),
                "rule order changed the best cost for {t}: {costs:?}"
            );
            compared += 1;
        } else {
            skipped += 1;
        }
    }
    assert!(compared >= 100, "too few saturated runs: {compared}");
    writeln!(report,
        "order independence: {compared} expressions saturated under 3 rule orders with identical best cost ({skipped} skipped: not saturated)"
    ).unwrap();
    report
}

pub fn test_semantics() -> String {
    let mut report = String::new();
    let mut rng = Rng(0x5eed_0000_0825);
    let rules = full_rules();
    let lim = Limits {
        iters: 4,
        nodes: 500,
        match_limit: 60,
        backoff: true,
    };
    let (mut improved, mut same, mut stops) = (0, 0, [0usize; 3]);
    let (mut before_total, mut after_total) = (0u64, 0u64);
    for _ in 0..2000 {
        let t = gen_term(&mut rng, 3);
        let (out, rep, _, _) = optimise(&t, &rules, &lim, &cost_weighted);
        for _ in 0..8 {
            let env: Vec<i64> = (0..3).map(|_| rng.small()).collect();
            assert_eq!(
                t.eval(&env),
                out.eval(&env),
                "extracted term differs: {t}  ->  {out}  at {env:?}"
            );
        }
        let (cb, ca) = (
            term_cost(&t, &cost_weighted),
            term_cost(&out, &cost_weighted),
        );
        assert!(ca <= cb);
        before_total += cb;
        after_total += ca;
        if ca < cb {
            improved += 1
        } else {
            same += 1
        }
        stops[match rep.stop {
            Stop::Saturated => 0,
            Stop::IterLimit => 1,
            Stop::NodeLimit => 2,
        }] += 1;
    }
    writeln!(report,
        "semantics: 2000 random terms x 8 inputs agree after saturation+extraction; improved {improved}, unchanged {same}; total cost {before_total} -> {after_total}"
    ).unwrap();
    writeln!(
        report,
        "           stop reasons: saturated {}, iteration limit {}, node limit {}",
        stops[0], stops[1], stops[2]
    )
    .unwrap();
    report
}
