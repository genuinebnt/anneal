//! The concrete interpreter: the oracle. `brute_force_failures` runs every input in the box and records which
//! assertions can fail, so every engine below can be compared with the truth.

use std::collections::BTreeSet;

use crate::lang::{Program, Stmt, eval_cond, eval_expr};

/// How one concrete run ended.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Res {
    Pass,
    Fail(usize),
    Pruned, // an assume failed
    OutOfFuel,
}

pub fn run_concrete(p: &Program, input: &[i64]) -> Res {
    let mut vals = input.to_vec();
    vals.resize(p.nin + p.nloc, 0);
    let mut fuel = 100_000;
    exec_concrete(&p.body, &mut vals, &mut fuel).unwrap_or(Res::Pass)
}
fn exec_concrete(stmts: &[Stmt], vals: &mut Vec<i64>, fuel: &mut i32) -> Option<Res> {
    for s in stmts {
        match s {
            Stmt::Assign(d, e) => vals[*d] = eval_expr(e, vals),
            Stmt::If(c, t, e) => {
                let r = if eval_cond(c, vals) {
                    exec_concrete(t, vals, fuel)
                } else {
                    exec_concrete(e, vals, fuel)
                };
                if r.is_some() {
                    return r;
                }
            }
            Stmt::While(c, body) => {
                while eval_cond(c, vals) {
                    *fuel -= 1;
                    if *fuel < 0 {
                        return Some(Res::OutOfFuel);
                    }
                    if let Some(r) = exec_concrete(body, vals, fuel) {
                        return Some(r);
                    }
                }
            }
            Stmt::Assert(id, c) => {
                if !eval_cond(c, vals) {
                    return Some(Res::Fail(*id));
                }
            }
            Stmt::Assume(c) => {
                if !eval_cond(c, vals) {
                    return Some(Res::Pruned);
                }
            }
        }
    }
    None
}

/// Ground truth: which assertions can fail on SOME input of the box (exhaustive).
pub fn brute_force_failures(p: &Program) -> BTreeSet<usize> {
    let mut failing = BTreeSet::new();
    let mut input: Vec<i64> = p.bounds.iter().map(|b| b.0).collect();
    loop {
        if let Res::Fail(id) = run_concrete(p, &input) {
            failing.insert(id);
        }
        let mut i = 0;
        loop {
            if i == input.len() {
                return failing;
            }
            if input[i] < p.bounds[i].1 {
                input[i] += 1;
                break;
            }
            input[i] = p.bounds[i].0;
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::{add, asg, assert_, k, lt, ne, prog, v};

    #[test]
    fn brute_force_finds_the_one_failing_input() {
        let p = prog("magic", 0, &[(-8, 8)], vec![assert_(0, ne(v(0), k(7)))]);
        assert_eq!(run_concrete(&p, &[7]), Res::Fail(0));
        assert_eq!(run_concrete(&p, &[6]), Res::Pass);
        assert_eq!(brute_force_failures(&p), BTreeSet::from([0]));
    }

    #[test]
    fn a_runaway_loop_runs_out_of_fuel() {
        let p = prog(
            "spin",
            1,
            &[(0, 0)],
            vec![Stmt::While(lt(k(0), k(1)), vec![asg(1, add(v(1), k(1)))])],
        );
        assert_eq!(run_concrete(&p, &[0]), Res::OutOfFuel);
    }
}
