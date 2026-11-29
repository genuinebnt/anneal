//! Model 4's solver: depth-first branch and bound for integer programs. Each node solves the LP relaxation; a
//! fractional variable splits it into x_j <= floor and x_j >= ceil, and a node whose bound cannot beat the best
//! integer answer so far is cut off.

use crate::lp::Lp;
use crate::simplex::{Rule, solve};

/// The search state: the best integer answer so far (objective, point) and the number of LP nodes solved.
pub struct BnB {
    pub(crate) best: Option<(f64, Vec<f64>)>,
    pub(crate) nodes: usize,
}

impl BnB {
    /// A fresh search: no incumbent yet, no nodes solved.
    pub fn new() -> BnB {
        BnB {
            best: None,
            nodes: 0,
        }
    }
    /// The best integer answer found: (objective, point).
    pub fn best(&self) -> Option<&(f64, Vec<f64>)> {
        self.best.as_ref()
    }
    /// How many LP relaxations the search solved.
    pub fn nodes(&self) -> usize {
        self.nodes
    }
}

impl Default for BnB {
    fn default() -> Self {
        BnB::new()
    }
}

/// Depth-first branch and bound on max c.x, A x <= b, x >= 0 integer. Relaxation = the LP without integrality.
pub fn branch_and_bound(lp: &Lp, st: &mut BnB) {
    st.nodes += 1;
    let Some(rel) = solve(lp, Rule::Bland).optimal() else {
        return;
    }; // infeasible node
    if let Some((best, _)) = &st.best
        && rel.obj <= best + 1e-9
    {
        return; // bound: the relaxation cannot beat the incumbent
    }
    // pick the most fractional variable
    let frac = |v: f64| (v - v.round()).abs();
    let Some(j) = (0..lp.n())
        .filter(|&j| frac(rel.x[j]) > 1e-7)
        .max_by(|&p, &q| frac(rel.x[p]).total_cmp(&frac(rel.x[q])))
    else {
        st.best = Some((rel.obj, rel.x.iter().map(|v| v.round()).collect())); // integral: new incumbent
        return;
    };
    let mut up_row = vec![0.0; lp.n()];
    up_row[j] = 1.0;
    let mut down_row = vec![0.0; lp.n()];
    down_row[j] = -1.0;
    // explore the branch the relaxation prefers first (better incumbents earlier => more pruning)
    let (fl, ce) = (rel.x[j].floor(), rel.x[j].ceil());
    let left = lp.with_row(up_row, fl); // x_j <= floor
    let right = lp.with_row(down_row, -ce); // x_j >= ceil
    if rel.x[j] - fl > 0.5 {
        branch_and_bound(&right, st);
        branch_and_bound(&left, st);
    } else {
        branch_and_bound(&left, st);
        branch_and_bound(&right, st);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fractional_relaxation_is_branched_to_the_integer_optimum() {
        // max x + y s.t. 2x + 2y <= 3: the LP optimum is 1.5, the integer optimum 1
        let lp = Lp::new(vec![vec![2.0, 2.0]], vec![3.0], vec![1.0, 1.0]);
        let mut st = BnB::new();
        branch_and_bound(&lp, &mut st);
        let (obj, x) = st.best().unwrap();
        assert_eq!((*obj, x.iter().sum::<f64>()), (1.0, 1.0));
        assert!(st.nodes() > 1, "the root alone is fractional");
    }
}
