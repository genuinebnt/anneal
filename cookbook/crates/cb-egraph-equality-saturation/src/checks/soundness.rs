//! Checks 1 and 2: every rule is sound on random values, and `rebuild` computes the same partition as an
//! independent brute-force congruence closure.

use std::fmt::Write as _;

use crate::checks::Rng;
use crate::egraph::{EGraph, ENode, Id};
use crate::lang::Op;
use crate::rules::{eval_pat, full_rules};

pub fn test_rules_sound() -> String {
    let mut report = String::new();
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for r in full_rules() {
        for _ in 0..500 {
            let vals: Vec<i64> = (0..r.nvars).map(|_| rng.small()).collect();
            assert_eq!(
                eval_pat(&r.lhs, &vals),
                eval_pat(&r.rhs, &vals),
                "rule {} is unsound for {vals:?}",
                r.name
            );
        }
    }
    writeln!(report,
        "rules: {} rewrite rules each agree with the evaluator on 500 random bindings (wrapping i64)",
        full_rules().len()
    ).unwrap();
    report
}

/// Independent congruence closure: naive union-find over the recorded nodes, repeated to a fixpoint.
pub fn test_congruence() -> String {
    let mut report = String::new();
    let mut rng = Rng(0xfeed_beef_1234_5678);
    let (mut trials, mut classes_total) = (0, 0);
    for _ in 0..300 {
        let mut eg = EGraph::default();
        let mut recorded: Vec<(Id, Op, Vec<Id>)> = vec![];
        let mut ids: Vec<Id> = vec![];
        let mut merges: Vec<(Id, Id)> = vec![];
        for v in 0..5u8 {
            let id = eg.add(ENode {
                op: Op::Var(v),
                kids: vec![],
            });
            recorded.push((id, Op::Var(v), vec![]));
            ids.push(id);
        }
        for _ in 0..(10 + rng.below(30)) {
            if rng.chance(60) {
                let op = [Op::Add, Op::Mul, Op::Sub][rng.below(3) as usize];
                let kids = vec![
                    ids[rng.below(ids.len() as u64) as usize],
                    ids[rng.below(ids.len() as u64) as usize],
                ];
                let id = eg.add(ENode {
                    op,
                    kids: kids.clone(),
                });
                recorded.push((id, op, kids));
                ids.push(id);
            } else {
                let (a, b) = (
                    ids[rng.below(ids.len() as u64) as usize],
                    ids[rng.below(ids.len() as u64) as usize],
                );
                eg.merge(a, b);
                merges.push((a, b));
            }
            if rng.chance(10) {
                eg.rebuild(); // rebuilds in the middle must not change the final answer
            }
        }
        eg.rebuild();
        eg.check_invariants();
        // oracle
        let n = eg.uf.len();
        let mut uf: Vec<usize> = (0..n).collect();
        fn f(uf: &mut [usize], mut x: usize) -> usize {
            while uf[x] != x {
                uf[x] = uf[uf[x]];
                x = uf[x];
            }
            x
        }
        for &(a, b) in &merges {
            let (ra, rb) = (f(&mut uf, a), f(&mut uf, b));
            uf[ra] = rb;
        }
        loop {
            let mut changed = false;
            for i in 0..recorded.len() {
                for j in (i + 1)..recorded.len() {
                    let (ni, nj) = (&recorded[i], &recorded[j]);
                    if ni.1 != nj.1 || ni.2.len() != nj.2.len() {
                        continue;
                    }
                    let same_kids =
                        ni.2.iter()
                            .zip(&nj.2)
                            .all(|(&x, &y)| f(&mut uf, x) == f(&mut uf, y));
                    if same_kids {
                        let (ra, rb) = (f(&mut uf, ni.0), f(&mut uf, nj.0));
                        if ra != rb {
                            uf[ra] = rb;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        for a in 0..n {
            for b in a..n {
                let oracle = f(&mut uf, a) == f(&mut uf, b);
                assert_eq!(
                    oracle,
                    eg.find(a) == eg.find(b),
                    "partition differs for ids {a} {b}"
                );
            }
        }
        trials += 1;
        classes_total += eg.classes.len();
    }
    writeln!(report,
        "congruence: {trials} random add/merge/rebuild sequences match brute-force closure ({classes_total} classes total); hash-cons invariant holds"
    ).unwrap();
    report
}
