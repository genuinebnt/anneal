//! The dense-tableau simplex solver. Phase 1 drives the artificial variables of the rows with b < 0 to zero (or proves
//! the LP infeasible), phase 2 optimises c. Two pivot rules: Dantzig (most negative reduced cost, can cycle) and Bland
//! (smallest index, always terminates). The final tableau gives the duals and the sensitivity ranges.

use std::collections::HashSet;

use crate::lp::{EPS, Lp};

/// The pivot rule: which column enters the basis (and, for Bland, which row leaves on a tie).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rule {
    Dantzig,
    Bland,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Step {
    Optimal,
    Unbounded,
    Cycled,
}

/// An optimal basic solution, with what the final tableau says about it.
#[derive(Clone, Debug)]
pub struct Solution {
    pub(crate) x: Vec<f64>,
    pub(crate) obj: f64,
    /// dual values, one per constraint row
    pub(crate) y: Vec<f64>,
    /// reduced costs of the original variables (>= 0 at optimum; 0 for basic ones)
    pub(crate) reduced: Vec<f64>,
    /// final tableau column of slack i (= how the basic values move when b_i grows by 1)
    slack_cols: Vec<Vec<f64>>,
    /// final basic values
    rhs: Vec<f64>,
    pub(crate) artificial_left: bool,
    pub(crate) iters: usize,
}

impl Solution {
    /// The optimal point x.
    pub fn x(&self) -> &[f64] {
        &self.x
    }
    /// The optimal objective c.x.
    pub fn obj(&self) -> f64 {
        self.obj
    }
    /// The dual values (shadow prices), one per constraint row.
    pub fn y(&self) -> &[f64] {
        &self.y
    }
    /// How many pivots the solve took, both phases.
    pub fn iters(&self) -> usize {
        self.iters
    }
}

/// How a solve ended.
#[derive(Debug)]
pub enum Outcome {
    Optimal(Solution),
    Infeasible,
    Unbounded,
    Cycled,
}

impl Outcome {
    /// The solution, if the LP had an optimum.
    pub fn optimal(self) -> Option<Solution> {
        if let Outcome::Optimal(s) = self {
            Some(s)
        } else {
            None
        }
    }
}

fn pivot(t: &mut [Vec<f64>], basis: &mut [usize], r: usize, c: usize) {
    let p = t[r][c];
    for v in t[r].iter_mut() {
        *v /= p;
    }
    let pivot_row = t[r].clone();
    for (i, row) in t.iter_mut().enumerate() {
        if i == r {
            continue;
        }
        let f = row[c];
        if f != 0.0 {
            for (v, pv) in row.iter_mut().zip(&pivot_row) {
                *v -= f * pv;
            }
        }
    }
    if r < basis.len() {
        basis[r] = c;
    }
}

/// Run simplex iterations on the tableau (last row = objective row `z - c.x = 0`, last column = rhs).
/// Only columns `< allowed` may enter the basis.
#[allow(clippy::ptr_arg)] // `basis.clone()` keeps each visited basis as a `Vec` to detect cycling
fn iterate(
    t: &mut [Vec<f64>],
    basis: &mut Vec<usize>,
    allowed: usize,
    rule: Rule,
    iters: &mut usize,
) -> Step {
    let m = basis.len();
    let rhs = t[0].len() - 1;
    let mut seen: HashSet<Vec<usize>> = HashSet::new();
    seen.insert(basis.clone());
    loop {
        // entering column: negative reduced cost in the z row
        let mut enter = None;
        for j in 0..allowed {
            if t[m][j] < -EPS {
                match rule {
                    Rule::Bland => {
                        enter = Some(j);
                        break; // smallest index
                    }
                    Rule::Dantzig => {
                        if enter.is_none_or(|e| t[m][j] < t[m][e]) {
                            enter = Some(j); // most negative, first index wins ties
                        }
                    }
                }
            }
        }
        let Some(j) = enter else { return Step::Optimal };
        // leaving row: minimum ratio test; ties broken per rule (this is exactly where cycling lives)
        let mut leave: Option<(usize, f64)> = None;
        for i in 0..m {
            if t[i][j] > EPS {
                let ratio = t[i][rhs] / t[i][j];
                let better = match leave {
                    None => true,
                    Some((li, lr)) => {
                        if ratio < lr - 1e-12 {
                            true
                        } else if (ratio - lr).abs() <= 1e-12 {
                            rule == Rule::Bland && basis[i] < basis[li]
                        } else {
                            false
                        }
                    }
                };
                if better {
                    leave = Some((i, ratio));
                }
            }
        }
        let Some((r, _)) = leave else {
            return Step::Unbounded;
        };
        pivot(t, basis, r, j);
        *iters += 1;
        if !seen.insert(basis.clone()) || *iters > 100_000 {
            return Step::Cycled;
        }
    }
}

/// Solves max c.x, A x <= b, x >= 0 with the two-phase simplex method under the given pivot rule.
#[allow(clippy::needless_range_loop)] // the loops follow the tableau's row and column indices
pub fn solve(lp: &Lp, rule: Rule) -> Outcome {
    let (n, m) = (lp.n(), lp.m());
    let flipped: Vec<bool> = lp.b.iter().map(|&b| b < 0.0).collect();
    let k = flipped.iter().filter(|&&f| f).count();
    let ncols = n + m + k;
    let mut t = vec![vec![0.0; ncols + 1]; m + 1];
    let mut basis = vec![0usize; m];
    let mut art = n + m;
    for i in 0..m {
        let s = if flipped[i] { -1.0 } else { 1.0 };
        for j in 0..n {
            t[i][j] = s * lp.a[i][j];
        }
        t[i][n + i] = s; // slack, +1 in the ORIGINAL row
        t[i][ncols] = s * lp.b[i];
        if flipped[i] {
            t[i][art] = 1.0;
            basis[i] = art;
            art += 1;
        } else {
            basis[i] = n + i;
        }
    }
    let mut iters = 0;
    if k > 0 {
        // phase 1: maximise -(sum of artificials)
        for j in n + m..ncols {
            t[m][j] = 1.0;
        }
        for i in 0..m {
            if basis[i] >= n + m {
                let row = t[i].clone();
                for (z, v) in t[m].iter_mut().zip(&row) {
                    *z -= v;
                }
            }
        }
        if iterate(&mut t, &mut basis, n + m, rule, &mut iters) == Step::Cycled {
            return Outcome::Cycled;
        }
        if t[m][ncols] < -1e-7 {
            return Outcome::Infeasible;
        }
        // drive artificial variables out of the basis (they sit at value 0)
        for i in 0..m {
            if basis[i] >= n + m
                && let Some(j) = (0..n + m).find(|&j| t[i][j].abs() > 1e-9)
            {
                pivot(&mut t, &mut basis, i, j);
            } // else: the row is redundant (all zero), leave it
        }
    }
    // phase 2: real objective
    for j in 0..=ncols {
        t[m][j] = 0.0;
    }
    for j in 0..n {
        t[m][j] = -lp.c[j];
    }
    for i in 0..m {
        let z = t[m][basis[i]];
        if z != 0.0 {
            let row = t[i].clone();
            for (zv, v) in t[m].iter_mut().zip(&row) {
                *zv -= z * v;
            }
        }
    }
    match iterate(&mut t, &mut basis, n + m, rule, &mut iters) {
        Step::Unbounded => return Outcome::Unbounded,
        Step::Cycled => return Outcome::Cycled,
        Step::Optimal => {}
    }
    let mut x = vec![0.0; n];
    for i in 0..m {
        if basis[i] < n {
            x[basis[i]] = t[i][ncols];
        }
    }
    Outcome::Optimal(Solution {
        obj: t[m][ncols],
        y: (0..m).map(|i| t[m][n + i]).collect(),
        reduced: (0..n).map(|j| t[m][j]).collect(),
        slack_cols: (0..m)
            .map(|i| (0..m).map(|r| t[r][n + i]).collect())
            .collect(),
        rhs: (0..m).map(|r| t[r][ncols]).collect(),
        artificial_left: basis.iter().any(|&b| b >= n + m),
        x,
        iters,
    })
}

/// Interval [lo, hi] of changes delta to b_i over which the final basis stays feasible.
pub fn rhs_range(sol: &Solution, i: usize) -> (f64, f64) {
    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
    for r in 0..sol.rhs.len() {
        let col = sol.slack_cols[i][r];
        if col > EPS {
            lo = lo.max(-sol.rhs[r] / col);
        } else if col < -EPS {
            hi = hi.min(-sol.rhs[r] / col);
        }
    }
    (lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_with_no_positive_entry_is_unbounded() {
        // max x + y  s.t. x - y <= 1: y can grow without limit
        let lp = Lp::new(vec![vec![1.0, -1.0]], vec![1.0], vec![1.0, 1.0]);
        assert!(matches!(solve(&lp, Rule::Dantzig), Outcome::Unbounded));
    }

    #[test]
    fn a_negative_rhs_runs_phase_one_and_can_prove_infeasibility() {
        // x >= 2 (written -x <= -2) and x <= 1
        let lp = Lp::new(vec![vec![-1.0], vec![1.0]], vec![-2.0, 1.0], vec![1.0]);
        assert!(matches!(solve(&lp, Rule::Bland), Outcome::Infeasible));
        // x >= 2 and x <= 5, max -x: phase 1 finds x = 2, which is optimal
        let lp = Lp::new(vec![vec![-1.0], vec![1.0]], vec![-2.0, 5.0], vec![-1.0]);
        let s = solve(&lp, Rule::Bland).optimal().unwrap();
        assert!((s.obj + 2.0).abs() < 1e-9);
    }

    #[test]
    fn a_slack_row_can_move_freely_in_one_direction() {
        // max x s.t. x <= 3, x <= 5: the second row is slack, so its b may fall by up to 2
        let lp = Lp::new(vec![vec![1.0], vec![1.0]], vec![3.0, 5.0], vec![1.0]);
        let s = solve(&lp, Rule::Bland).optimal().unwrap();
        let (lo, hi) = rhs_range(&s, 1);
        assert!((lo + 2.0).abs() < 1e-9 && hi.is_infinite(), "({lo}, {hi})");
        assert_eq!(s.y[1], 0.0, "a slack row has a zero shadow price");
    }
}
