//! DPLL(T) in miniature. Tseitin encoding to CNF, a DPLL boolean core with unit propagation, the theory solver
//! as a check on every partial assignment, and minimised theory lemmas learnt on each conflict. `solve_f` is the
//! entry point.

use std::collections::HashMap;

use crate::formula::F;
use crate::theory::{Con, negate_con, theory_search};

#[derive(Default, Clone, Debug)]
pub(crate) struct Stats {
    pub(crate) queries: usize,
    pub(crate) theory_calls: usize,
    pub(crate) learnt: usize,
}

struct Cnf {
    clauses: Vec<Vec<i32>>,
    atoms: Vec<Option<Con>>, // index = boolean variable (1-based, slot 0 unused)
    ids: HashMap<Con, i32>,
}

impl Cnf {
    fn new() -> Cnf {
        Cnf {
            clauses: vec![],
            atoms: vec![None],
            ids: HashMap::new(),
        }
    }
    fn fresh(&mut self, a: Option<Con>) -> i32 {
        self.atoms.push(a);
        (self.atoms.len() - 1) as i32
    }
    /// Only the "g implies children" direction is emitted: sound for NNF formulas (the encoding is monotone in g).
    fn enc(&mut self, f: &F) -> i32 {
        match f {
            F::Le(l) => {
                let con: Con = (l.t.iter().map(|(&v, &c)| (v, c)).collect(), l.k);
                if let Some(&id) = self.ids.get(&con) {
                    return id;
                }
                let id = self.fresh(Some(con.clone()));
                self.ids.insert(con, id);
                id
            }
            F::And(v) => {
                let lits: Vec<i32> = v.iter().map(|c| self.enc(c)).collect();
                let g = self.fresh(None);
                for l in lits {
                    self.clauses.push(vec![-g, l]);
                }
                g
            }
            F::Or(v) => {
                let lits: Vec<i32> = v.iter().map(|c| self.enc(c)).collect();
                let g = self.fresh(None);
                let mut cl = vec![-g];
                cl.extend(lits);
                self.clauses.push(cl);
                g
            }
            F::True | F::False => unreachable!("smart constructors remove constants"),
        }
    }
}

struct Dpll<'a> {
    cnf: Cnf,
    bounds: &'a [(i64, i64)],
    stats: &'a mut Stats,
}

impl Dpll<'_> {
    fn theory(&mut self, lits: &[i32]) -> Option<Vec<i64>> {
        self.stats.theory_calls += 1;
        let cons: Vec<Con> = lits
            .iter()
            .map(|&l| {
                let c = self.cnf.atoms[l.unsigned_abs() as usize].clone().unwrap();
                if l > 0 { c } else { negate_con(&c) }
            })
            .collect();
        let mut lo: Vec<i64> = self.bounds.iter().map(|b| b.0).collect();
        let mut hi: Vec<i64> = self.bounds.iter().map(|b| b.1).collect();
        theory_search(&cons, &mut lo, &mut hi)
    }

    /// Deletion-based minimisation of an infeasible literal set: smaller lemmas prune more of the search.
    fn minimise(&mut self, lits: Vec<i32>) -> Vec<i32> {
        let mut core = lits;
        for i in (0..core.len()).rev() {
            let mut t = core.clone();
            t.remove(i);
            if self.theory(&t).is_none() {
                core = t;
            }
        }
        core
    }

    fn dpll(&mut self, mut a: Vec<i8>) -> Option<Vec<i64>> {
        // unit propagation to a fixpoint (clauses include learnt theory lemmas)
        loop {
            let mut changed = false;
            for ci in 0..self.cnf.clauses.len() {
                let (mut unassigned, mut n_un, mut sat) = (0i32, 0, false);
                for &l in &self.cnf.clauses[ci] {
                    match a[l.unsigned_abs() as usize] {
                        0 => {
                            n_un += 1;
                            unassigned = l;
                        }
                        s if (s > 0) == (l > 0) => {
                            sat = true;
                            break;
                        }
                        _ => {}
                    }
                }
                if sat {
                    continue;
                }
                if n_un == 0 {
                    return None;
                }
                if n_un == 1 {
                    a[unassigned.unsigned_abs() as usize] = if unassigned > 0 { 1 } else { -1 };
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // theory check on the atoms assigned so far (early pruning)
        let lits: Vec<i32> = (1..a.len())
            .filter(|&v| self.cnf.atoms[v].is_some() && a[v] != 0)
            .map(|v| v as i32 * a[v] as i32)
            .collect();
        let Some(model) = self.theory(&lits) else {
            let core = self.minimise(lits);
            self.cnf.clauses.push(core.iter().map(|l| -l).collect());
            self.stats.learnt += 1;
            return None;
        };
        // branch on a literal of the first unsatisfied clause; none left means the formula is satisfied
        let mut pick = None;
        'outer: for cl in &self.cnf.clauses {
            let mut first = None;
            for &l in cl {
                match a[l.unsigned_abs() as usize] {
                    0 => first = first.or(Some(l)),
                    s if (s > 0) == (l > 0) => continue 'outer,
                    _ => {}
                }
            }
            pick = first;
            break;
        }
        let Some(l) = pick else { return Some(model) };
        for lit in [l, -l] {
            let mut b = a.clone();
            b[lit.unsigned_abs() as usize] = if lit > 0 { 1 } else { -1 };
            if let Some(m) = self.dpll(b) {
                return Some(m);
            }
        }
        None
    }
}

/// Is there an integer point inside `bounds` satisfying `f`? Returns a model (one value per unknown).
pub(crate) fn solve_f(f: &F, bounds: &[(i64, i64)], stats: &mut Stats) -> Option<Vec<i64>> {
    stats.queries += 1;
    match f {
        F::True => return Some(bounds.iter().map(|b| b.0).collect()),
        F::False => return None,
        _ => {}
    }
    let mut cnf = Cnf::new();
    let root = cnf.enc(f);
    cnf.clauses.push(vec![root]);
    let n = cnf.atoms.len();
    let mut d = Dpll { cnf, bounds, stats };
    d.dpll(vec![0; n])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formula::{Lin, eq0, f_and, f_or, le};

    #[test]
    fn a_disjunction_needs_the_boolean_core() {
        // (x = 3 or x = -3) and x >= 0: only x = 3
        let x = Lin::var(0);
        let f = f_and(vec![
            f_or(vec![
                eq0(&x.add(&Lin::konst(3), -1)),
                eq0(&x.add(&Lin::konst(3), 1)),
            ]),
            le(x.scale(-1)),
        ]);
        let mut stats = Stats::default();
        assert_eq!(solve_f(&f, &[(-5, 5)], &mut stats), Some(vec![3]));
        assert_eq!(stats.queries, 1);
    }

    #[test]
    fn a_theory_conflict_is_learnt_as_a_lemma() {
        // x <= 0 and x >= 1, hidden behind an `or` so the boolean core must try and fail
        let x = Lin::var(0);
        let below = le(x.clone());
        let above = le(x.scale(-1).add(&Lin::konst(1), 1));
        let f = f_and(vec![f_or(vec![below.clone(), below]), above]);
        let mut stats = Stats::default();
        assert_eq!(solve_f(&f, &[(-5, 5)], &mut stats), None);
        assert!(stats.learnt >= 1);
    }
}
