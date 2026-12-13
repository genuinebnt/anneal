//! The concolic driver (DART / SAGE): run on a concrete input, track the path condition on the side, then negate
//! one decision at a time and solve for the next input. Generational search runs every feasible path once.

use std::collections::{BTreeMap, BTreeSet};

use crate::concrete::Res;
use crate::formula::{F, Lin, f_and, neg};
use crate::lang::{Program, Stmt, eval_cond, eval_expr, eval_lin, to_f};
use crate::solver::{Stats, solve_f};
use crate::symbolic::PathKey;

struct CRun {
    outcome: Res,
    dirs: Vec<bool>,
    trace: Vec<F>, // the constraint actually taken at each decision
}

fn concolic_run(p: &Program, input: &[i64], bound: usize) -> CRun {
    let mut vals = input.to_vec();
    vals.resize(p.nin + p.nloc, 0);
    let mut lins: Vec<Lin> = (0..p.nin).map(Lin::var).collect();
    lins.extend((0..p.nloc).map(|_| Lin::konst(0)));
    let mut run = CRun {
        outcome: Res::Pass,
        dirs: vec![],
        trace: vec![],
    };
    if let Some(o) = exec_concolic(&p.body, &mut vals, &mut lins, &mut run, bound) {
        run.outcome = o;
    }
    run
}

fn decide(run: &mut CRun, f_pos: F, taken: bool) {
    if matches!(f_pos, F::True | F::False) {
        return; // constant: not a decision, mirrors the symbolic engine
    }
    run.dirs.push(taken);
    run.trace.push(if taken { f_pos } else { neg(&f_pos) });
}

fn exec_concolic(
    stmts: &[Stmt],
    vals: &mut Vec<i64>,
    lins: &mut Vec<Lin>,
    run: &mut CRun,
    bound: usize,
) -> Option<Res> {
    for s in stmts {
        match s {
            Stmt::Assign(d, e) => {
                let (nv, nl) = (eval_expr(e, vals), eval_lin(e, lins));
                vals[*d] = nv;
                lins[*d] = nl;
            }
            Stmt::If(c, t, e) => {
                let taken = eval_cond(c, vals);
                decide(run, to_f(c, lins, true), taken);
                let r = if taken {
                    exec_concolic(t, vals, lins, run, bound)
                } else {
                    exec_concolic(e, vals, lins, run, bound)
                };
                if r.is_some() {
                    return r;
                }
            }
            Stmt::While(c, body) => {
                let mut iter = 0;
                loop {
                    let taken = eval_cond(c, vals);
                    decide(run, to_f(c, lins, true), taken);
                    if !taken {
                        break;
                    }
                    if iter == bound {
                        return Some(Res::OutOfFuel); // truncated path, same rule as the symbolic bound
                    }
                    iter += 1;
                    if let Some(r) = exec_concolic(body, vals, lins, run, bound) {
                        return Some(r);
                    }
                }
            }
            Stmt::Assert(id, c) => {
                let f = to_f(c, lins, true);
                let ok = eval_cond(c, vals);
                decide(run, f, ok);
                if !ok {
                    return Some(Res::Fail(*id));
                }
            }
            Stmt::Assume(c) => {
                let f = to_f(c, lins, true);
                let ok = eval_cond(c, vals);
                decide(run, f, ok);
                if !ok {
                    return Some(Res::Pruned);
                }
            }
        }
    }
    None
}

/// What the concolic search found.
pub struct Dart {
    pub(crate) runs: usize,
    pub(crate) found_at: BTreeMap<usize, usize>, // assertion -> number of the run that first failed it
    pub(crate) paths: BTreeSet<PathKey>,
    pub(crate) bugs: BTreeMap<usize, Vec<i64>>,
}

impl Dart {
    /// How many concrete runs the search made.
    pub fn runs(&self) -> usize {
        self.runs
    }

    /// The first failing input found for each assertion.
    pub fn bugs(&self) -> &BTreeMap<usize, Vec<i64>> {
        &self.bugs
    }
}

/// GENERATIONAL SEARCH: an input made by negating decision i carries the bound i + 1 and only negates decisions from there
/// on. Earlier ones were already expanded by an ancestor; negating them again would only re-run covered paths. The solver
/// and the symbolic shadow are exact here, so every child follows the predicted prefix and no path is ever run twice.
pub fn dart(p: &Program, bound: usize, start: Vec<i64>) -> Dart {
    let mut stats = Stats::default();
    let mut out = Dart {
        runs: 0,
        found_at: BTreeMap::new(),
        paths: BTreeSet::new(),
        bugs: BTreeMap::new(),
    };
    let mut queue = vec![(start, 0usize, None::<Vec<bool>>)]; // input, generation bound, predicted decision prefix
    let mut seen_paths: BTreeSet<Vec<bool>> = BTreeSet::new();
    while let Some((input, first, predicted)) = queue.pop() {
        let r = concolic_run(p, &input, bound);
        out.runs += 1;
        if let Some(prefix) = predicted {
            assert!(
                r.dirs.starts_with(&prefix),
                "{}: divergence, {input:?} left the predicted path",
                p.name
            );
        }
        assert!(
            seen_paths.insert(r.dirs.clone()),
            "{}: path run twice by {input:?}",
            p.name
        );
        match r.outcome {
            Res::Pass => {
                out.paths.insert((r.dirs.clone(), None));
            }
            Res::Fail(id) => {
                out.bugs.entry(id).or_insert_with(|| input.clone());
                out.found_at.entry(id).or_insert(out.runs);
                out.paths.insert((r.dirs.clone(), Some(id)));
            }
            _ => {}
        }
        for i in first..r.trace.len() {
            let mut cs: Vec<F> = r.trace[..i].to_vec();
            cs.push(neg(&r.trace[i]));
            if let Some(m) = solve_f(&f_and(cs), &p.bounds, &mut stats) {
                let mut prefix = r.dirs[..=i].to_vec();
                prefix[i] = !prefix[i];
                queue.push((m, i + 1, Some(prefix)));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::{assert_, eq, gt, iff, k, ne, prog, v};

    #[test]
    fn every_feasible_path_gets_exactly_one_run() {
        // two independent ifs: four paths
        let p = prog(
            "two_ifs",
            0,
            &[(-5, 5), (-5, 5)],
            vec![
                iff(gt(v(0), k(0)), vec![], vec![]),
                iff(gt(v(1), k(0)), vec![], vec![]),
            ],
        );
        let d = dart(&p, 4, vec![0, 0]);
        assert_eq!((d.runs(), d.paths.len()), (4, 4));
    }

    #[test]
    fn negating_a_decision_finds_an_exact_value() {
        let p = prog(
            "needle",
            0,
            &[(-1000, 1000)],
            vec![iff(
                eq(v(0), k(42)),
                vec![assert_(0, ne(k(0), k(0)))],
                vec![],
            )],
        );
        let d = dart(&p, 4, vec![0]);
        assert_eq!(d.bugs().get(&0), Some(&vec![42]));
        assert_eq!(d.found_at[&0], 2, "the seed run, then the negated branch");
    }
}
