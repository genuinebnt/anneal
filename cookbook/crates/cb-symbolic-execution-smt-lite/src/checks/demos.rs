//! The three demos, each asserting what it shows: path explosion and how merging tames it (check (f)), a needle
//! concolic testing finds and random testing misses, and why a bounded proof is only as good as its bound.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::checks::{Rng, replay};
use crate::concolic::dart;
use crate::concrete::{Res, brute_force_failures, run_concrete};
use crate::lang::{Stmt, add, asg, assert_, eq, gt, iff, k, lt, ne, prog, v};
use crate::symbolic::Engine;

/// Path explosion: k independent branches give 2^k paths; merging collapses them to one state.
pub fn demo_path_explosion() -> String {
    let mut report = String::new();
    writeln!(
        report,
        "path explosion (8 inputs in {{-1,0,1}}, count how many are positive, assert count != 5):"
    )
    .unwrap();
    let n = 8;
    let mut body = vec![];
    for i in 0..n {
        body.push(iff(gt(v(i), k(0)), vec![asg(n, add(v(n), k(1)))], vec![]));
    }
    body.push(assert_(0, ne(v(n), k(5))));
    let p = prog("count_positive", 1, &vec![(-1, 1); n], body);
    let truth = brute_force_failures(&p);
    let mut fork = Engine::new(&p, false, 4);
    fork.run();
    let mut merged = Engine::new(&p, true, 4);
    merged.run();
    writeln!(
        report,
        "  fork:  {} paths, {} forks, {} solver queries, {} theory calls",
        fork.paths.len(),
        fork.forks,
        fork.stats.queries,
        fork.stats.theory_calls
    )
    .unwrap();
    writeln!(
        report,
        "  merge: {} merges, {} fresh unknowns, {} solver queries, {} theory calls",
        merged.merges,
        merged.bounds.len() - n,
        merged.stats.queries,
        merged.stats.theory_calls
    )
    .unwrap();
    assert_eq!(truth, BTreeSet::from([0]));
    assert_eq!(fork.bugs.keys().copied().collect::<BTreeSet<_>>(), truth);
    assert_eq!(merged.bugs.keys().copied().collect::<BTreeSet<_>>(), truth);
    assert!(fork.paths.len() > 200, "expected about 2^8 paths");
    writeln!(
        report,
        "  largest merged path condition: {} formula nodes after {} merges",
        merged.max_pc_nodes, merged.merges
    )
    .unwrap();
    assert!(
        merged.max_pc_nodes <= 40 * n,
        "merged path conditions must grow linearly, got {}",
        merged.max_pc_nodes
    );
    replay(&p, &fork.bugs);
    replay(&p, &merged.bugs);
    report
}

/// Concolic finds a needle that random testing misses.
pub fn demo_concolic_needle() -> String {
    let mut report = String::new();
    let p = prog(
        "needle",
        0,
        &[(-1000, 1000), (-1000, 1000)],
        vec![iff(
            eq(v(0), k(777)),
            vec![iff(
                eq(v(1), k(-333)),
                vec![assert_(0, ne(k(0), k(0)))],
                vec![],
            )],
            vec![],
        )],
    );
    let d = dart(&p, 4, vec![0, 0]);
    assert_eq!(d.bugs.get(&0), Some(&vec![777, -333]));
    replay(&p, &d.bugs);
    let mut rng = Rng(99);
    let mut random_hits = 0;
    for _ in 0..50_000 {
        let input = [rng.range(-1000, 1000), rng.range(-1000, 1000)];
        if matches!(run_concrete(&p, &input), Res::Fail(_)) {
            random_hits += 1;
        }
    }
    writeln!(report,
        "concolic needle: x==777 && y==-333 in a 2001x2001 box: found on run {} of {} (seed input (0,0)); 50000 random inputs hit it {} times",
        d.found_at[&0], d.runs, random_hits
    ).unwrap();
    assert_eq!(
        (d.found_at[&0], d.runs),
        (3, 3),
        "three feasible paths, one run each"
    );
    report
}

/// A bounded "no bug" is only as good as the loop bound.
pub fn demo_loop_bound() -> String {
    let mut report = String::new();
    let p = prog(
        "loop_sum_wide",
        2,
        &[(0, 12)],
        vec![
            Stmt::While(
                lt(v(2), v(0)),
                vec![asg(1, add(v(1), v(2))), asg(2, add(v(2), k(1)))],
            ),
            assert_(0, ne(v(1), k(45))), // 0+1+...+9 = 45, needs x = 10 (10 iterations)
        ],
    );
    let truth = brute_force_failures(&p);
    writeln!(
        report,
        "loop bound: assertion can fail = {truth:?} (needs 10 iterations)"
    )
    .unwrap();
    for bound in [4usize, 9, 10, 12] {
        let mut e = Engine::new(&p, false, bound);
        e.run();
        let found = e.bugs.contains_key(&0);
        writeln!(
            report,
            "  bound {bound:>2}: bug found {found:<5} bound hits {}",
            e.bound_hits
        )
        .unwrap();
        assert_eq!(found, bound >= 10);
        assert_eq!(
            e.bound_hits > 0,
            bound < 12,
            "bound hits are the honest signal that the result is not a proof"
        );
    }
    report
}
