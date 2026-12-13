//! Check (d): the same comparisons on 400 random programs with nested ifs, input-bounded loops, assumes and
//! several asserts.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::checks::{Rng, replay};
use crate::concolic::dart;
use crate::concrete::brute_force_failures;
use crate::lang::{
    Cond, Expr, Rel, Stmt, add, asg, assert_, cand, cmp, cnot, iff, k, lt, mul, prog, sub, v,
};
use crate::symbolic::Engine;

// Random programs: inputs v0, v1; data locals v2, v3; v4 and v5 count the loops at nesting depth 0 and 1.
fn gen_linear(rng: &mut Rng) -> Expr {
    // lean on the inputs: a condition over the zero-initialised locals alone is constant and never forks
    let leaf = |rng: &mut Rng| match rng.below(20) {
        0..=9 => v(rng.below(2) as usize),
        10..=15 => v(2 + rng.below(2) as usize),
        _ => k(rng.range(-3, 3)),
    };
    let a = leaf(rng);
    match rng.below(4) {
        0 => add(a, leaf(rng)),
        1 => sub(a, leaf(rng)),
        2 => mul(rng.range(-2, 2), a),
        _ => a,
    }
}
fn gen_cond(rng: &mut Rng) -> Cond {
    let atom = |rng: &mut Rng| {
        let rel = [Rel::Lt, Rel::Le, Rel::Eq, Rel::Ne, Rel::Gt, Rel::Ge][rng.below(6) as usize];
        cmp(gen_linear(rng), rel, gen_linear(rng))
    };
    let a = atom(rng);
    match rng.below(10) {
        0 => cand(a, atom(rng)),
        1 => Cond::Or(Box::new(a), Box::new(atom(rng))),
        2 => cnot(a),
        _ => a,
    }
}
fn gen_block(rng: &mut Rng, depth: usize, next_assert: &mut usize) -> Vec<Stmt> {
    let mut out = vec![];
    for _ in 0..(1 + rng.below(3)) {
        match rng.below(12) {
            0..=2 if depth < 2 => {
                let c = gen_cond(rng);
                let then = gen_block(rng, depth + 1, next_assert);
                out.push(iff(c, then, gen_block(rng, depth + 1, next_assert)));
            }
            3 if depth < 2 => {
                let counter = 4 + depth;
                let limit = if rng.chance(70) {
                    v(rng.below(2) as usize)
                } else {
                    k(rng.range(1, 3))
                };
                let mut body = gen_block(rng, depth + 1, next_assert);
                body.push(asg(counter, add(v(counter), k(1))));
                out.push(asg(counter, k(0)));
                out.push(Stmt::While(lt(v(counter), limit), body));
            }
            4..=5 => {
                out.push(assert_(*next_assert, gen_cond(rng)));
                *next_assert += 1;
            }
            6 => out.push(Stmt::Assume(gen_cond(rng))),
            _ => out.push(asg(2 + rng.below(2) as usize, gen_linear(rng))),
        }
    }
    out
}

pub fn test_random_programs() -> String {
    let mut report = String::new();
    let mut rng = Rng(0x0000_d1ff_0824);
    let n = 400;
    let (mut failing, mut merges, mut paths) = (0, 0, 0);
    for case in 0..n {
        let mut asserts = 0;
        let mut body = gen_block(&mut rng, 0, &mut asserts);
        body.extend(gen_block(&mut rng, 0, &mut asserts));
        body.extend(gen_block(&mut rng, 0, &mut asserts));
        body.push(assert_(asserts, gen_cond(&mut rng)));
        let p = prog("random", 4, &[(-3, 3), (-3, 3)], body);
        let truth = brute_force_failures(&p);
        let mut fork = Engine::new(&p, false, 4);
        fork.run();
        let mut merged = Engine::new(&p, true, 4);
        merged.run();
        assert_eq!(
            (fork.bound_hits, merged.bound_hits),
            (0, 0),
            "case {case}: loop limits never exceed 3"
        );
        for (name, bugs) in [("fork", &fork.bugs), ("merge", &merged.bugs)] {
            assert_eq!(
                bugs.keys().copied().collect::<BTreeSet<_>>(),
                truth,
                "case {case}: {name} engine: {:?}",
                p.body
            );
            replay(&p, bugs);
        }
        let d = dart(&p, 4, vec![0, 0]);
        // a seed run that fails an `assume` still reaches the rest through the negated decision
        assert_eq!(
            d.bugs.keys().copied().collect::<BTreeSet<_>>(),
            truth,
            "case {case}: concolic: {:?}",
            p.body
        );
        replay(&p, &d.bugs);
        assert_eq!(
            d.paths, fork.paths,
            "case {case}: path sets differ: {:?}",
            p.body
        );
        failing += usize::from(!truth.is_empty());
        merges += merged.merges;
        paths += fork.paths.len();
    }
    writeln!(report,
        "random programs: {n} (ifs, input-bounded loops, assume): fork, merge, concolic = exhaustive execution; {failing} have a failing assert, {paths} paths, {merges} merges"
    ).unwrap();
    assert!(
        failing > n / 5 && failing < n && merges > n,
        "generator too weak: {failing} failing, {merges} merges"
    );
    report
}
