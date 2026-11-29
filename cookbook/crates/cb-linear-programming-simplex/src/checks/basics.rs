//! The basics: a textbook LP with its duals and a sensitivity range, unbounded and infeasible LPs, Beale's cycling
//! example, and 1500 random LPs against the brute-force oracle with every certificate checked.

use crate::checks::Rng;
use crate::checks::oracle::{brute_force, random_lp};
use crate::lp::{Lp, close};
use crate::simplex::{Outcome, Rule, Solution, rhs_range, solve};

fn beale_lp() -> Lp {
    // max 3/4 x1 - 20 x2 + 1/2 x3 - 6 x4  (Beale's cycling example, textbook form)
    Lp {
        a: vec![
            vec![0.25, -8.0, -1.0, 9.0],
            vec![0.5, -12.0, -0.5, 3.0],
            vec![0.0, 0.0, 1.0, 0.0],
        ],
        b: vec![0.0, 0.0, 1.0],
        c: vec![0.75, -20.0, 0.5, -6.0],
    }
}

pub fn demo_basics() {
    // max 3x + 5y  s.t. x <= 4, 2y <= 12, 3x + 2y <= 18   (textbook: optimum 36 at (2, 6))
    let lp = Lp {
        a: vec![vec![1.0, 0.0], vec![0.0, 2.0], vec![3.0, 2.0]],
        b: vec![4.0, 12.0, 18.0],
        c: vec![3.0, 5.0],
    };
    let s = solve(&lp, Rule::Bland).optimal().unwrap();
    println!(
        "textbook LP: obj {} at x = {:?}, duals {:?}",
        s.obj, s.x, s.y
    );
    assert!(close(s.obj, 36.0) && close(s.x[0], 2.0) && close(s.x[1], 6.0));
    assert!(close(s.y[0], 0.0) && close(s.y[1], 1.5) && close(s.y[2], 1.0)); // shadow prices
    let (lo, hi) = rhs_range(&s, 2);
    println!(
        "  b_3 may move in [{lo:.2}, {hi:.2}] with shadow price {} per unit",
        s.y[2]
    );
    assert!(close(lo, -6.0) && close(hi, 6.0));
    let bumped = Lp {
        b: vec![4.0, 12.0, 21.0],
        ..lp.clone()
    };
    assert!(close(
        solve(&bumped, Rule::Bland).optimal().unwrap().obj,
        36.0 + 3.0 * 1.0
    ));

    // unbounded: max x + y s.t. x - y <= 1
    let unb = Lp {
        a: vec![vec![1.0, -1.0]],
        b: vec![1.0],
        c: vec![1.0, 1.0],
    };
    assert!(matches!(solve(&unb, Rule::Bland), Outcome::Unbounded));
    // infeasible: x <= -1 with x >= 0 (needs phase 1 to notice)
    let inf = Lp {
        a: vec![vec![1.0]],
        b: vec![-1.0],
        c: vec![1.0],
    };
    assert!(matches!(solve(&inf, Rule::Bland), Outcome::Infeasible));
    // phase 1 that succeeds: max -x - y  s.t. x + y >= 2 (as -x - y <= -2), x <= 5
    let two = Lp {
        a: vec![vec![-1.0, -1.0], vec![1.0, 0.0]],
        b: vec![-2.0, 5.0],
        c: vec![-1.0, -1.0],
    };
    let s2 = solve(&two, Rule::Bland).optimal().unwrap();
    assert!(close(s2.obj, -2.0));
    println!("basics ok: optimum, shadow prices, unbounded, infeasible, phase 1");
}

pub fn demo_cycling() {
    let lp = beale_lp();
    let d = solve(&lp, Rule::Dantzig);
    let b = solve(&lp, Rule::Bland);
    println!(
        "Beale's example: Dantzig rule -> {}",
        match &d {
            Outcome::Cycled => "CYCLES (a basis repeats, no progress)".to_string(),
            Outcome::Optimal(s) =>
                format!("optimal {} (did not cycle with this tie-breaking)", s.obj),
            o => format!("{o:?}"),
        }
    );
    let sb = b.optimal().expect("Bland's rule must terminate");
    println!(
        "                 Bland rule   -> optimal {} in {} pivots",
        sb.obj, sb.iters
    );
    assert!(close(sb.obj, 1.25));
    assert!(
        matches!(d, Outcome::Cycled),
        "Beale's LP is the classic example where Dantzig with lowest-index ties cycles"
    );
}

pub(crate) fn check_certificates(lp: &Lp, s: &Solution) {
    assert!(lp.is_feasible(&s.x, 1e-6), "primal feasibility");
    assert!(s.y.iter().all(|&y| y >= -1e-7), "dual feasibility: y >= 0");
    for j in 0..lp.n() {
        let aty: f64 = (0..lp.m()).map(|i| lp.a[i][j] * s.y[i]).sum();
        assert!(
            aty >= lp.c[j] - 1e-6,
            "dual feasibility: A^T y >= c (col {j})"
        );
        // complementary slackness: x_j > 0 => dual constraint tight
        assert!(
            s.x[j].abs() < 1e-7 || (aty - lp.c[j]).abs() < 1e-6,
            "complementary slackness (vars)"
        );
    }
    for i in 0..lp.m() {
        let ax: f64 = lp.a[i].iter().zip(&s.x).map(|(a, x)| a * x).sum();
        assert!(
            s.y[i].abs() < 1e-7 || (lp.b[i] - ax).abs() < 1e-6,
            "complementary slackness (rows)"
        );
    }
    let dual_obj: f64 = lp.b.iter().zip(&s.y).map(|(b, y)| b * y).sum();
    assert!(
        close(dual_obj, s.obj),
        "strong duality: b.y == c.x ({dual_obj} vs {})",
        s.obj
    );
}

pub fn random_verification() {
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let (mut opt, mut infeas) = (0, 0);
    let (mut dantzig_pivots, mut bland_pivots, mut cycles) = (0, 0, 0);
    let mut ranged = 0;
    for _ in 0..1500 {
        let lp = random_lp(&mut rng);
        let brute = brute_force(&lp);
        let out = solve(&lp, Rule::Bland);
        match (&out, brute) {
            (Outcome::Optimal(s), Some(v)) => {
                opt += 1;
                assert!(
                    close(s.obj, v),
                    "simplex {} vs brute force {v} on {lp:?}",
                    s.obj
                );
                check_certificates(&lp, s);
                bland_pivots += s.iters;
                // independent dual solve gives the same value
                let dual = solve(&lp.dual(), Rule::Bland)
                    .optimal()
                    .expect("dual of a feasible bounded LP");
                assert!(
                    close(-dual.obj, s.obj),
                    "dual LP optimum equals primal optimum"
                );
                // sensitivity: move b_i inside the allowable range, optimum moves by y_i * delta
                if !s.artificial_left {
                    for i in 0..lp.m() {
                        let (lo, hi) = rhs_range(s, i);
                        for bound in [lo, hi] {
                            if bound.is_finite() && bound.abs() < 1e6 {
                                let delta = 0.9 * bound;
                                let mut moved = lp.clone();
                                moved.b[i] += delta;
                                let ns = solve(&moved, Rule::Bland)
                                    .optimal()
                                    .expect("still feasible inside range");
                                assert!(
                                    close(ns.obj, s.obj + s.y[i] * delta),
                                    "range check row {i}"
                                );
                                ranged += 1;
                            }
                        }
                    }
                    // a non-basic variable only enters once its cost rises by its reduced cost
                    for j in 0..lp.n() {
                        if s.reduced[j] > 1e-7 {
                            let mut c2 = lp.clone();
                            c2.c[j] += 0.9 * s.reduced[j];
                            assert!(close(
                                solve(&c2, Rule::Bland).optimal().unwrap().obj,
                                s.obj + s.x[j] * 0.9 * s.reduced[j]
                            ));
                        }
                    }
                }
                match solve(&lp, Rule::Dantzig) {
                    Outcome::Optimal(d) => {
                        assert!(close(d.obj, s.obj));
                        dantzig_pivots += d.iters;
                    }
                    Outcome::Cycled => cycles += 1,
                    o => panic!("Dantzig disagrees: {o:?}"),
                }
            }
            (Outcome::Infeasible, None) => infeas += 1,
            (o, b) => panic!("mismatch: simplex {o:?} vs brute force {b:?} on {lp:?}"),
        }
    }
    println!(
        "1500 random LPs: {opt} optimal, {infeas} infeasible, all objectives equal brute force; strong duality, complementary slackness, dual-LP solve and {ranged} RHS-range checks passed"
    );
    println!(
        "  pivots (optimal LPs): Bland {bland_pivots}, Dantzig {dantzig_pivots}; Dantzig cycles on {cycles}"
    );
    assert!(opt > 300 && infeas > 20);
}
