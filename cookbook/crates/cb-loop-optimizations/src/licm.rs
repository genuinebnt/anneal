//! Loop-invariant code motion. An instruction moves to the preheader when its operands are invariant, its
//! destination has one definition in the loop that dominates every use there, and it is SAFE to run early: its block
//! dominates every exit, or it is pure and its destination is dead after the loop. `Load` and `Check` can trap, so
//! they need the first kind of safety, and a load also needs no store to its array inside the loop.

use std::collections::{BTreeSet, HashSet};

use crate::analysis::{ensure_preheader, for_each_loop, liveness, loop_defs};
use crate::cfg::{Cfg, Loop};
use crate::ir::{Func, Ins, Reg};

fn uses_dominated_by(f: &Func, c: &Cfg, lp: &Loop, d: Reg, at: (usize, usize)) -> bool {
    for &b in &lp.body {
        for (j, ins) in f.blocks[b].ins.iter().enumerate() {
            if (b, j) != at
                && ins.uses().contains(&d)
                && !((b == at.0 && j > at.1) || (b != at.0 && c.dominates(at.0, b)))
            {
                return false;
            }
        }
        if f.blocks[b].term.uses().contains(&d) && !(b == at.0 || c.dominates(at.0, b)) {
            return false;
        }
    }
    true
}
fn licm_loop(f: &mut Func, c: &Cfg, lp: &Loop) -> usize {
    let (livein, _) = liveness(f);
    let defs = loop_defs(f, &lp.body);
    let mut stored = BTreeSet::new();
    for &b in &lp.body {
        for ins in &f.blocks[b].ins {
            if let Ins::Store(a, ..) = ins {
                stored.insert(*a);
            }
        }
    }
    let (mut exit_src, mut exit_live) = (vec![], BTreeSet::new());
    for &b in &lp.body {
        for s in f.blocks[b].term.succs() {
            if !lp.body.contains(&s) {
                exit_src.push(b);
                exit_live.extend(livein[s].iter().copied());
            }
        }
    }
    let order: Vec<usize> = c
        .rpo
        .iter()
        .copied()
        .filter(|b| lp.body.contains(b))
        .collect();
    let (mut hoisted, mut hoisted_set, mut hoisted_defs) = (vec![], HashSet::new(), HashSet::new());
    let mut changed = true;
    while changed {
        changed = false;
        for &b in &order {
            for (k, ins) in f.blocks[b].ins.iter().enumerate() {
                if hoisted_set.contains(&(b, k)) {
                    continue;
                }
                let nonspec = matches!(ins, Ins::Load(..) | Ins::Check(..));
                if !ins.is_pure() && !nonspec {
                    continue;
                }
                let invariant = ins.uses().iter().all(|u| match defs.get(u) {
                    None => true,
                    Some(1) => hoisted_defs.contains(u),
                    _ => false,
                });
                if !invariant {
                    continue;
                }
                if let Ins::Load(_, a, _) = ins
                    && stored.contains(a)
                {
                    continue;
                }
                if let Some(d) = ins.def()
                    && (defs[&d] != 1 || !uses_dominated_by(f, c, lp, d, (b, k)))
                {
                    continue;
                }
                let dom_exits = exit_src.iter().all(|&e| c.dominates(b, e));
                if nonspec && !dom_exits {
                    continue; // may trap: never speculate
                }
                if !dom_exits && ins.def().is_some_and(|d| exit_live.contains(&d)) {
                    continue; // the zero-trip path would observe the clobbered value
                }
                hoisted.push((b, k));
                hoisted_set.insert((b, k));
                if let Some(d) = ins.def() {
                    hoisted_defs.insert(d);
                }
                changed = true;
            }
        }
    }
    if hoisted.is_empty() {
        return 0;
    }
    let Some(ph) = ensure_preheader(f, c, lp) else {
        return 0;
    };
    let moved: Vec<Ins> = hoisted.iter().map(|&(b, k)| f.blocks[b].ins[k]).collect();
    let mut rm = hoisted.clone();
    rm.sort_by(|a, b| b.cmp(a));
    for (b, k) in rm {
        f.blocks[b].ins.remove(k);
    }
    let n = moved.len();
    f.blocks[ph].ins.extend(moved);
    n
}
pub(crate) fn licm(f: &mut Func) -> usize {
    for_each_loop(f, licm_loop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::front::{E, S, lower};
    use crate::interp::interp;
    use crate::ir::BOp;

    fn loads_after_entry(f: &Func) -> usize {
        f.blocks[1..]
            .iter()
            .flat_map(|b| &b.ins)
            .filter(|i| matches!(i, Ins::Load(..)))
            .count()
    }

    #[test]
    fn a_load_leaves_a_do_while_but_stays_in_a_top_tested_for() {
        let acc = S::Assign(
            2,
            E::Bin(
                BOp::Add,
                Box::new(E::V(2)),
                Box::new(E::Ld(1, Box::new(E::C(3)), true)),
            ),
        );
        let mut for_loop = lower(&[S::For {
            iv: 8,
            lo: 0,
            hi: E::V(0),
            step: 1,
            body: vec![acc.clone()],
        }]);
        let mut do_loop = lower(&[S::DoWhile {
            iv: 8,
            n: E::V(0),
            body: vec![acc],
        }]);
        licm(&mut for_loop);
        licm(&mut do_loop);
        assert!(
            loads_after_entry(&for_loop) >= 1,
            "the body of a for may never run"
        );
        assert_eq!(
            loads_after_entry(&do_loop),
            0,
            "a do-while body always runs"
        );
    }

    #[test]
    fn hoisting_keeps_the_result() {
        // for i in 0..n { v2 = v3 * 5 + i }: `v3 * 5` is invariant
        let body = vec![S::Assign(
            2,
            E::Bin(
                BOp::Add,
                Box::new(E::Bin(BOp::Mul, Box::new(E::V(3)), Box::new(E::C(5)))),
                Box::new(E::V(8)),
            ),
        )];
        let f0 = lower(&[S::For {
            iv: 8,
            lo: 0,
            hi: E::V(0),
            step: 1,
            body,
        }]);
        let mut f = f0.clone();
        assert!(licm(&mut f) > 0);
        for n in 0..6 {
            let regs = [n, 0, 0, 7, 0, 0, 0, 0];
            assert_eq!(interp(&f0, &regs, &[]).0, interp(&f, &regs, &[]).0);
        }
    }
}
