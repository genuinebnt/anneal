//! 3000 random matches: every compiler, and its DAG, against the naive matcher on every value; exhaustiveness and
//! redundancy against brute force. Prints the size and speed table.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::rc::Rc;

use crate::checks::inputs::{PAT_DEPTH, Rng, random_arms, universe};
use crate::compile::{HEURISTICS, compile_backtracking, compile_tree};
use crate::matrix::Matrix;
use crate::naive::{expand, match_simple, naive_match};
use crate::tree::{Tree, dag_size, never_retests, run, share, tree_size};
use crate::types::{BOOL, BYTE, INT, LIST, OPT, PAIR, RGB, TREE, Value, sorted};
use crate::usefulness::{missing_case, redundant_arms, unguarded_rows};

// ---------------------------------------------------------------- verification

#[derive(Default)]
struct Totals {
    values: usize,
    exhaustive: usize,
    redundant: usize,
    guarded: usize,
    tree_nodes: [usize; 5],
    dag_nodes: [usize; 5],
    tests: [usize; 5],
}
/// 3000 random matches: every compiler and its DAG against the naive matcher, both warnings against brute force.
pub fn random_differential(r: &mut Rng) -> String {
    let mut out = String::new();
    let scrutinees = [BOOL, RGB, OPT, LIST, PAIR, TREE, INT];
    // random patterns inspect paths of length at most PAT_DEPTH (constructors at depth budget 0 have no arguments)
    let universes: Vec<Vec<Value>> = (0..BYTE).map(|t| universe(t, PAT_DEPTH + 1)).collect();
    let mut t = Totals::default();
    for case in 0..3000 {
        let ty = scrutinees[case % scrutinees.len()];
        let arms = random_arms(r, ty);
        let m = Matrix::new(ty, &arms);
        let mut compiled: Vec<Rc<Tree>> = HEURISTICS.iter().map(|&h| compile_tree(&m, h)).collect();
        for tree in &compiled {
            assert!(
                never_retests(tree, &mut vec![]),
                "decision trees test every occurrence at most once per path"
            );
        }
        compiled.push(compile_backtracking(&m));
        let shared: Vec<Rc<Tree>> = compiled
            .iter()
            .map(|c| share(c, &mut HashMap::new()))
            .collect();
        for (i, c) in compiled.iter().enumerate() {
            t.tree_nodes[i] += tree_size(c);
            let n = dag_size(c, &mut HashSet::new());
            assert!(n <= tree_size(c));
            t.dag_nodes[i] += n;
        }
        let mut selected = HashSet::new();
        let mut falls_through_unguarded = false;
        let cover = unguarded_rows(&arms);
        for v in &universes[ty] {
            let want = sorted(naive_match(&arms, v));
            if let Some((a, _)) = &want {
                selected.insert(*a);
            }
            for (i, c) in compiled.iter().enumerate() {
                assert_eq!(
                    sorted(run(c, v, &mut t.tests[i])),
                    want,
                    "compiler {i} disagrees on {v:?} for {arms:?}"
                );
                assert_eq!(
                    sorted(run(&shared[i], v, &mut 0)),
                    want,
                    "the shared DAG must behave like the tree"
                );
            }
            falls_through_unguarded |= !cover
                .iter()
                .any(|row| match_simple(&row[0], v, &mut vec![]));
            t.values += 1;
        }
        // exhaustiveness against brute force; the witness must describe only unmatched values, and at least one
        let missing = missing_case(ty, &arms);
        assert_eq!(
            missing.is_some(),
            falls_through_unguarded,
            "exhaustiveness of {arms:?}: witness {missing:?}"
        );
        match &missing {
            None => t.exhaustive += 1,
            Some(w) => {
                let instances: Vec<&Value> = universes[ty]
                    .iter()
                    .filter(|v| expand(w).iter().any(|p| match_simple(p, v, &mut vec![])))
                    .collect();
                assert!(!instances.is_empty(), "witness {w:?} has no instance");
                for v in instances {
                    assert!(
                        !cover
                            .iter()
                            .any(|row| match_simple(&row[0], v, &mut vec![])),
                        "witness instance {v:?} is matched: {arms:?}"
                    );
                }
            }
        }
        // redundancy against brute force: arm i is useful iff some value reaches it when only unguarded arms above can stop it
        let redundant = redundant_arms(ty, &arms);
        for i in 0..arms.len() {
            let above = unguarded_rows(&arms[..i]);
            let reachable = universes[ty].iter().any(|v| {
                expand(&arms[i].pat)
                    .iter()
                    .any(|p| match_simple(p, v, &mut vec![]))
                    && !above
                        .iter()
                        .any(|row| match_simple(&row[0], v, &mut vec![]))
            });
            assert_eq!(
                !redundant.contains(&i),
                reachable,
                "redundancy of arm {i} in {arms:?}"
            );
            assert!(
                !(redundant.contains(&i) && selected.contains(&i)),
                "an arm reported redundant was selected"
            );
        }
        t.redundant += redundant.len();
        t.guarded += arms.iter().filter(|a| a.guard.is_some()).count();
    }
    writeln!(out,
        "-- 3000 random matches, {} (match, value) pairs: 4 decision trees, their DAGs and the backtracking automaton all equal the naive matcher",
        t.values
    ).unwrap();
    writeln!(out,
        "   exhaustiveness (with checked witnesses) and per-arm redundancy equal brute force: {} exhaustive, {} redundant arms, {} guarded arms",
        t.exhaustive, t.redundant, t.guarded
    ).unwrap();
    writeln!(
        out,
        "   {:<24} {:>11} {:>10} {:>16}",
        "compiler", "tree nodes", "DAG nodes", "tests per value"
    )
    .unwrap();
    for (i, name) in compiler_names().iter().enumerate() {
        writeln!(
            out,
            "   {:<24} {:>11} {:>10} {:>16.3}",
            name,
            t.tree_nodes[i],
            t.dag_nodes[i],
            t.tests[i] as f64 / t.values as f64
        )
        .unwrap();
    }
    out
}
pub(crate) fn compiler_names() -> [String; 5] {
    let h = |i: usize| format!("tree/{:?}", HEURISTICS[i]);
    [h(0), h(1), h(2), h(3), "backtracking".into()]
}
