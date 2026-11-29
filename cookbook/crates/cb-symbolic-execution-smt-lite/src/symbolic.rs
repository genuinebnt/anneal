//! The symbolic engine. Inputs are unknowns, variables hold linear expressions, and a path condition records the
//! branches taken. In fork mode each feasible branch becomes its own state; in merge mode the end states of an
//! `if` or a loop are joined into one, with fresh unknowns DEFINED per incoming path.

use std::collections::{BTreeMap, BTreeSet};

use crate::formula::{F, Lin, eq0, f_and, f_or, f_size, f_vars, neg};
use crate::lang::{Cond, Program, Stmt, eval_lin, to_f};
use crate::solver::{Stats, solve_f};

#[derive(Clone)]
struct State {
    vars: Vec<Lin>,
    pc: Vec<F>,
    dirs: Vec<bool>, // direction of every non-constant decision, to compare path sets with the concolic driver
}

pub(crate) type PathKey = (Vec<bool>, Option<usize>); // (decisions, failing assertion if any)

/// The symbolic engine for one program. `merge` picks state merging over forking, and `loop_bound` is how many
/// times a loop is unrolled. Call `run`, then read `bugs` and `bound_hits`.
pub struct Engine<'a> {
    prog: &'a Program,
    pub(crate) bounds: Vec<(i64, i64)>, // inputs first, then fresh merge variables
    merge: bool,
    loop_bound: usize,
    pub(crate) stats: Stats,
    pub(crate) forks: usize,
    pub(crate) bound_hits: usize,
    pub(crate) paths: BTreeSet<PathKey>,
    pub(crate) bugs: BTreeMap<usize, Vec<i64>>,
    pub(crate) merges: usize,
    pub(crate) max_pc_nodes: usize, // largest merged path condition, in formula nodes
    /// merge variable -> its `guard => v = value` constraints. They DEFINE `v` and restrict nothing else (the guards are
    /// mutually exclusive), so they live outside the path conditions: an outer merge must not copy them into its guards.
    defs: BTreeMap<usize, Vec<F>>,
}

impl<'a> Engine<'a> {
    pub fn new(prog: &'a Program, merge: bool, loop_bound: usize) -> Self {
        Engine {
            prog,
            bounds: prog.bounds.clone(),
            merge,
            loop_bound,
            stats: Stats::default(),
            forks: 0,
            bound_hits: 0,
            paths: BTreeSet::new(),
            bugs: BTreeMap::new(),
            merges: 0,
            max_pc_nodes: 0,
            defs: BTreeMap::new(),
        }
    }

    fn sat(&mut self, pc: &[F], extra: F) -> Option<Vec<i64>> {
        let mut all = pc.to_vec();
        all.push(extra);
        // cone of influence: add the definitions of every merge variable the query mentions, directly or through another
        let mut mentioned = BTreeSet::new();
        for f in &all {
            f_vars(f, &mut mentioned);
        }
        let mut work: Vec<usize> = mentioned.iter().copied().collect();
        while let Some(v) = work.pop() {
            for d in self.defs.get(&v).into_iter().flatten() {
                let mut more = BTreeSet::new();
                f_vars(d, &mut more);
                work.extend(more.into_iter().filter(|&w| mentioned.insert(w)));
                all.push(d.clone());
            }
        }
        solve_f(&f_and(all), &self.bounds, &mut self.stats)
    }

    pub fn run(&mut self) {
        let p = self.prog;
        let mut vars: Vec<Lin> = (0..p.nin).map(Lin::var).collect();
        vars.extend((0..p.nloc).map(|_| Lin::konst(0)));
        let ends = self.exec_block(
            &p.body,
            State {
                vars,
                pc: vec![],
                dirs: vec![],
            },
        );
        for s in ends {
            self.paths.insert((s.dirs, None));
        }
    }

    /// The first counterexample found for each assertion that can fail (inputs only).
    pub fn bugs(&self) -> &BTreeMap<usize, Vec<i64>> {
        &self.bugs
    }

    /// Paths cut off at the loop bound. When this is not zero, "no bug found" is not a proof.
    pub fn bound_hits(&self) -> usize {
        self.bound_hits
    }

    fn exec_block(&mut self, stmts: &[Stmt], st: State) -> Vec<State> {
        let mut cur = vec![st];
        for s in stmts {
            let mut next = vec![];
            for st in cur {
                next.extend(self.exec_stmt(s, st));
            }
            cur = next;
            if cur.is_empty() {
                break;
            }
        }
        cur
    }

    /// Split a state on formula `f`. Returns (state for f, state for not f), each only if feasible.
    fn branch(&mut self, st: State, f: F) -> (Option<State>, Option<State>) {
        match f {
            F::True => return (Some(st), None),
            F::False => return (None, Some(st)),
            _ => {}
        }
        let nf = neg(&f);
        let t_ok = self.sat(&st.pc, f.clone()).is_some();
        let e_ok = self.sat(&st.pc, nf.clone()).is_some();
        if t_ok && e_ok {
            self.forks += 1;
        }
        let mk = |mut s: State, dir: bool, c: F, both: bool| {
            s.dirs.push(dir);
            if both {
                s.pc.push(c); // when only one side is feasible the path condition already implies it
            }
            s
        };
        (
            t_ok.then(|| mk(st.clone(), true, f, t_ok && e_ok)),
            e_ok.then(|| mk(st, false, nf, t_ok && e_ok)),
        )
    }

    fn exec_stmt(&mut self, s: &Stmt, mut st: State) -> Vec<State> {
        match s {
            Stmt::Assign(d, e) => {
                st.vars[*d] = eval_lin(e, &st.vars);
                vec![st]
            }
            Stmt::If(c, t, e) => {
                let f = to_f(c, &st.vars, true);
                let (ts, es) = self.branch(st, f);
                let mut out = vec![];
                if let Some(s) = ts {
                    out.extend(self.exec_block(t, s));
                }
                if let Some(s) = es {
                    out.extend(self.exec_block(e, s));
                }
                self.maybe_merge(out)
            }
            Stmt::While(c, body) => {
                let exits = self.exec_while(c, body, st);
                self.maybe_merge(exits)
            }
            Stmt::Assume(c) => {
                let f = to_f(c, &st.vars, true);
                match f {
                    F::True => vec![st],
                    F::False => vec![],
                    _ => {
                        if self.sat(&st.pc, f.clone()).is_some() {
                            st.dirs.push(true);
                            st.pc.push(f);
                            vec![st]
                        } else {
                            vec![]
                        }
                    }
                }
            }
            Stmt::Assert(id, c) => {
                let f = to_f(c, &st.vars, true);
                let nf = neg(&f);
                let fail = if nf == F::False {
                    None
                } else {
                    self.sat(&st.pc, nf.clone())
                };
                if let Some(model) = &fail {
                    self.bugs
                        .entry(*id)
                        .or_insert_with(|| model[..self.prog.nin].to_vec());
                    let mut d = st.dirs.clone();
                    if f != F::False {
                        d.push(false);
                    }
                    self.paths.insert((d, Some(*id)));
                }
                if f == F::False {
                    return vec![];
                }
                if f == F::True {
                    return vec![st];
                }
                if self.sat(&st.pc, f.clone()).is_none() {
                    return vec![];
                }
                st.dirs.push(true);
                if fail_feasible(&fail) {
                    st.pc.push(f);
                }
                vec![st]
            }
        }
    }

    fn exec_while(&mut self, c: &Cond, body: &[Stmt], st: State) -> Vec<State> {
        let mut cur = vec![st];
        let mut exits = vec![];
        for iter in 0..=self.loop_bound {
            let mut next = vec![];
            for s in cur {
                let f = to_f(c, &s.vars, true);
                let (t, e) = self.branch(s, f);
                exits.extend(e);
                if let Some(t) = t {
                    if iter == self.loop_bound {
                        self.bound_hits += 1; // this path wants more iterations than we unroll
                    } else {
                        next.extend(self.exec_block(body, t));
                    }
                }
            }
            cur = next;
            if cur.is_empty() {
                break;
            }
            if self.merge && cur.len() >= 2 {
                cur = vec![self.merge_states(cur)];
            }
        }
        exits
    }

    fn maybe_merge(&mut self, states: Vec<State>) -> Vec<State> {
        if self.merge && states.len() >= 2 {
            vec![self.merge_states(states)]
        } else {
            states
        }
    }

    /// ite-merge: each differing variable becomes a fresh unknown constrained per incoming path condition.
    fn merge_states(&mut self, states: Vec<State>) -> State {
        self.merges += 1;
        let nv = states[0].vars.len();
        // The conjuncts the states share (everything from before they forked) are kept ONCE. Only what each state added
        // since, its suffix, goes into the disjunction and the guards. Copying whole path conditions instead mentions the old
        // one four times per two-way merge, so the formula grows as 4^merges (and DPLL's recursion depth with it).
        let mut shared = 0;
        while states
            .iter()
            .all(|s| s.pc.get(shared).is_some_and(|f| *f == states[0].pc[shared]))
        {
            shared += 1;
        }
        let guards: Vec<F> = states
            .iter()
            .map(|s| f_and(s.pc[shared..].to_vec()))
            .collect();
        // The states come from different sides of some fork, so each suffix holds a decision that excludes the others.
        assert!(
            guards.iter().all(|g| *g != F::True),
            "a state with nothing of its own cannot be told apart"
        );
        let mut pc = states[0].pc[..shared].to_vec();
        let any = f_or(guards.clone());
        if any != F::True {
            pc.push(any);
        }
        let mut out = State {
            vars: states[0].vars.clone(),
            pc,
            dirs: vec![],
        };
        for j in 0..nv {
            if states.iter().all(|s| s.vars[j] == states[0].vars[j]) {
                continue;
            }
            let (mut lo, mut hi) = (i64::MAX, i64::MIN);
            for s in &states {
                let (a, b) = s.vars[j].range(&self.bounds);
                lo = lo.min(a);
                hi = hi.max(b);
            }
            self.bounds.push((lo, hi));
            let fresh = Lin::var(self.bounds.len() - 1);
            let defs = states
                .iter()
                .zip(&guards)
                .map(|(s, guard)| f_or(vec![neg(guard), eq0(&fresh.add(&s.vars[j], -1))]))
                .collect();
            self.defs.insert(self.bounds.len() - 1, defs);
            out.vars[j] = fresh;
        }
        self.max_pc_nodes = self.max_pc_nodes.max(out.pc.iter().map(f_size).sum());
        out
    }
}

fn fail_feasible(m: &Option<Vec<i64>>) -> bool {
    m.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::{asg, assert_, ge, gt, iff, k, lt, prog, sub, v};

    fn abs_program() -> Program {
        prog(
            "abs",
            1,
            &[(-8, 8)],
            vec![
                iff(
                    lt(v(0), k(0)),
                    vec![asg(1, sub(k(0), v(0)))],
                    vec![asg(1, v(0))],
                ),
                assert_(0, ge(v(1), k(0))),
            ],
        )
    }

    #[test]
    fn a_safe_program_is_proved_on_every_path() {
        for merge in [false, true] {
            let p = abs_program();
            let mut e = Engine::new(&p, merge, 4);
            e.run();
            assert!(e.bugs().is_empty());
            assert_eq!(e.bound_hits(), 0);
        }
    }

    #[test]
    fn forking_splits_and_merging_joins() {
        let p = abs_program();
        let mut fork = Engine::new(&p, false, 4);
        fork.run();
        let mut merged = Engine::new(&p, true, 4);
        merged.run();
        assert_eq!((fork.forks, fork.paths.len()), (1, 2));
        assert_eq!(merged.merges, 1);
        assert_eq!(
            merged.bounds.len(),
            2,
            "one fresh unknown for the variable the branches disagree on"
        );
    }

    #[test]
    fn a_counterexample_is_an_input_that_fails() {
        let p = prog(
            "gt",
            0,
            &[(-8, 8), (-8, 8)],
            vec![assert_(0, gt(v(0), v(1)))],
        );
        let mut e = Engine::new(&p, false, 4);
        e.run();
        let input = &e.bugs()[&0];
        assert!(input[0] <= input[1]);
    }
}
