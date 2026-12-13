//! Check (a): the solver agrees with brute force on 3000 random formulas, and every model satisfies its formula.

use std::fmt::Write as _;

use crate::checks::Rng;
use crate::formula::{F, Lin, eq0, eval_f, f_and, f_or, le, neg};
use crate::solver::{Stats, solve_f};

fn gen_atom(rng: &mut Rng, nv: usize) -> F {
    let mut l = Lin::konst(rng.range(-4, 4));
    for _ in 0..(1 + rng.below(3)) {
        l = l.add(
            &Lin::var(rng.below(nv as u64) as usize).scale(rng.range(-2, 2)),
            1,
        );
    }
    if rng.chance(25) { eq0(&l) } else { le(l) }
}
fn gen_f(rng: &mut Rng, nv: usize, depth: u32) -> F {
    if depth == 0 || rng.chance(25) {
        return gen_atom(rng, nv);
    }
    let kids: Vec<F> = (0..(2 + rng.below(2)))
        .map(|_| gen_f(rng, nv, depth - 1))
        .collect();
    let f = if rng.chance(50) {
        f_and(kids)
    } else {
        f_or(kids)
    };
    if rng.chance(20) { neg(&f) } else { f }
}

pub fn test_solver_vs_brute_force() -> String {
    let mut report = String::new();
    let mut rng = Rng(0x0005_a750_17e4);
    let bounds = vec![(-3i64, 3i64); 3];
    let mut stats = Stats::default();
    let (mut sat_count, mut unsat_count) = (0, 0);
    for _ in 0..3000 {
        let f = gen_f(&mut rng, 3, 3);
        let mut brute = false;
        'o: for a in -3..=3 {
            for b in -3..=3 {
                for c in -3..=3 {
                    if eval_f(&f, &[a, b, c]) {
                        brute = true;
                        break 'o;
                    }
                }
            }
        }
        let got = solve_f(&f, &bounds, &mut stats);
        assert_eq!(
            got.is_some(),
            brute,
            "solver disagrees with brute force on {f:?}"
        );
        if let Some(m) = got {
            assert!(
                m.iter().zip(&bounds).all(|(x, b)| b.0 <= *x && *x <= b.1),
                "model outside the box"
            );
            assert!(eval_f(&f, &m), "model does not satisfy the formula");
            sat_count += 1;
        } else {
            unsat_count += 1;
        }
    }
    writeln!(report,
        "solver: 3000 random constraint sets agree with brute force over a 7^3 box ({sat_count} sat, {unsat_count} unsat); {} theory calls, {} learnt lemmas",
        stats.theory_calls, stats.learnt
    ).unwrap();
    assert!(
        sat_count > 500 && unsat_count > 500,
        "generator should produce both outcomes"
    );
    report
}
