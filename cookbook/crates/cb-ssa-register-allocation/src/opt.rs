//! SSA optimisations, run to a fixpoint: constant folding and propagation, copy propagation, branch folding, removal of
//! unreachable blocks and dead code elimination. In SSA "which definition reaches here?" is just the variable's name,
//! so each pass is a few map lookups.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::dom::rpo_order;
use crate::ir::{BinOp, Func, Inst, Opnd, Rhs, Term, Var, var_of};

#[derive(Default, Debug, Clone)]
pub struct OptStats {
    /// Uses of a constant variable replaced by the constant.
    pub const_props: usize,
    /// Uses of a copy replaced by its source.
    pub copy_props: usize,
    /// Instructions with constant operands folded to a constant.
    pub folds: usize,
    /// Dead definitions removed.
    pub dead_removed: usize,
    /// Branches on a constant turned into jumps.
    pub branches_folded: usize,
    /// Unreachable blocks removed.
    pub blocks_removed: usize,
}

fn simplify_rhs(rhs: &Rhs) -> Option<Opnd> {
    use Opnd::{Const, Var};
    match *rhs {
        Rhs::Bin(op, Const(a), Const(b)) => Some(Const(op.eval(a, b))),
        Rhs::Bin(BinOp::Add, x, Const(0)) | Rhs::Bin(BinOp::Add, Const(0), x) => Some(x),
        Rhs::Bin(BinOp::Sub, x, Const(0)) => Some(x),
        Rhs::Bin(BinOp::Mul, x, Const(1)) | Rhs::Bin(BinOp::Mul, Const(1), x) => Some(x),
        Rhs::Bin(BinOp::Mul, _, Const(0)) | Rhs::Bin(BinOp::Mul, Const(0), _) => Some(Const(0)),
        Rhs::Bin(op, Var(a), Var(b)) if a == b => match op {
            BinOp::Sub | BinOp::Lt | BinOp::Ne => Some(Const(0)),
            BinOp::Eq | BinOp::Le => Some(Const(1)),
            _ => None,
        },
        _ => None,
    }
}

/// Folding plus constant AND copy propagation. In SSA both are the same move: replace uses of `d` by what `d` is a copy of.
fn propagate_and_fold(f: &mut Func, st: &mut OptStats) -> bool {
    let mut changed = false;
    for blk in &mut f.blocks {
        for inst in &mut blk.insts {
            if let Inst::Def(_, rhs) = inst
                && let Some(o) = simplify_rhs(rhs)
            {
                *rhs = Rhs::Copy(o);
                st.folds += 1;
                changed = true;
            }
        }
    }
    let mut repl: HashMap<Var, Opnd> = HashMap::new();
    for blk in &f.blocks {
        for inst in &blk.insts {
            if let Inst::Def(d, Rhs::Copy(o)) = inst {
                repl.insert(*d, *o);
            }
        }
        for ph in &blk.phis {
            // A phi whose inputs are all one value (ignoring itself) is just a copy of that value.
            let distinct: BTreeSet<Opnd> = ph
                .args
                .iter()
                .map(|a| a.1)
                .filter(|o| *o != Opnd::Var(ph.dst))
                .collect();
            if distinct.len() == 1 {
                repl.insert(ph.dst, *distinct.iter().next().unwrap());
            }
        }
    }
    if repl.is_empty() {
        return changed;
    }
    let resolve = |mut o: Opnd| {
        for _ in 0..1000 {
            match o {
                Opnd::Var(x) if repl.contains_key(&x) => o = repl[&x],
                _ => break,
            }
        }
        o
    };
    for blk in &mut f.blocks {
        let mut fix = |op: &mut Opnd| {
            if let Opnd::Var(_) = *op {
                let new = resolve(*op);
                if new != *op {
                    match new {
                        Opnd::Const(_) => st.const_props += 1,
                        Opnd::Var(_) => st.copy_props += 1,
                    }
                    *op = new;
                    changed = true;
                }
            }
        };
        for ph in blk.phis.iter_mut() {
            ph.args.iter_mut().for_each(|a| fix(&mut a.1));
        }
        for inst in blk.insts.iter_mut() {
            inst.operands_mut().into_iter().for_each(&mut fix);
        }
        blk.term.operands_mut().into_iter().for_each(&mut fix);
    }
    changed
}

fn remove_unreachable(f: &mut Func, st: &mut OptStats) -> bool {
    let order = rpo_order(f);
    if order.len() == f.blocks.len() {
        return false;
    }
    let mut map = vec![usize::MAX; f.blocks.len()];
    let mut keep: Vec<usize> = order.clone();
    keep.sort();
    for (new, &old) in keep.iter().enumerate() {
        map[old] = new;
    }
    let mut blocks = vec![];
    for &old in &keep {
        let mut blk = f.blocks[old].clone();
        for ph in blk.phis.iter_mut() {
            ph.args.retain(|a| map[a.0] != usize::MAX);
            ph.args.iter_mut().for_each(|a| a.0 = map[a.0]);
        }
        match &mut blk.term {
            Term::Jump(t) => *t = map[*t],
            Term::Branch(_, t, e) => {
                *t = map[*t];
                *e = map[*e];
            }
            Term::Ret(_) => {}
        }
        blocks.push(blk);
    }
    st.blocks_removed += f.blocks.len() - blocks.len();
    f.blocks = blocks;
    true
}

fn simplify_cfg(f: &mut Func, st: &mut OptStats) -> bool {
    let mut changed = false;
    for b in 0..f.blocks.len() {
        match f.blocks[b].term {
            Term::Branch(Opnd::Const(k), t, e) => {
                let (taken, dead) = if k != 0 { (t, e) } else { (e, t) };
                f.blocks[b].term = Term::Jump(taken);
                if dead != taken {
                    f.blocks[dead]
                        .phis
                        .iter_mut()
                        .for_each(|ph| ph.args.retain(|a| a.0 != b));
                }
                st.branches_folded += 1;
                changed = true;
            }
            Term::Branch(_, t, e) if t == e => {
                f.blocks[b].term = Term::Jump(t);
                changed = true;
            }
            _ => {}
        }
    }
    changed | remove_unreachable(f, st)
}

/// Mark-and-sweep from the observable roots (terminators, stores); also kills dead phi cycles that refcounting would keep.
fn dce(f: &mut Func, st: &mut OptStats) -> bool {
    enum Loc {
        Inst(usize, usize),
        Phi(usize, usize),
    }
    let mut loc: HashMap<Var, Loc> = HashMap::new();
    let mut live: HashSet<Var> = HashSet::new();
    let mut work: Vec<Var> = vec![];
    for (b, blk) in f.blocks.iter().enumerate() {
        for (i, ph) in blk.phis.iter().enumerate() {
            loc.insert(ph.dst, Loc::Phi(b, i));
        }
        for (i, inst) in blk.insts.iter().enumerate() {
            match inst.def() {
                Some(d) => {
                    loc.insert(d, Loc::Inst(b, i));
                }
                None => work.extend(inst.uses()),
            }
        }
        work.extend(blk.term.uses());
    }
    while let Some(x) = work.pop() {
        if !live.insert(x) {
            continue;
        }
        match loc.get(&x) {
            Some(&Loc::Inst(b, i)) => work.extend(f.blocks[b].insts[i].uses()),
            Some(&Loc::Phi(b, i)) => {
                work.extend(f.blocks[b].phis[i].args.iter().filter_map(|a| var_of(a.1)))
            }
            None => {} // parameter
        }
    }
    let before = f.count_insts();
    for blk in &mut f.blocks {
        blk.phis.retain(|p| live.contains(&p.dst));
        blk.insts
            .retain(|i| i.def().is_none_or(|d| live.contains(&d)));
    }
    let removed = before - f.count_insts();
    st.dead_removed += removed;
    removed > 0
}

pub(crate) fn optimise(f: &mut Func) -> OptStats {
    let mut st = OptStats::default();
    loop {
        let mut c = propagate_and_fold(f, &mut st);
        c |= simplify_cfg(f, &mut st);
        c |= dce(f, &mut st);
        if !c {
            return st;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dom::compute_dom;
    use crate::interp::interp;
    use crate::source::{Prog, Stmt, bin, c, eval_prog, lower_prog, v};
    use crate::ssa::{check_ssa, to_ssa};

    #[test]
    fn a_branch_on_a_constant_is_folded_away() {
        // x = 2 * 3; if 1 < 0 { x = 100 }; return x + n
        let p = Prog {
            nparams: 1,
            nvars: 2,
            body: vec![
                Stmt::Assign(1, bin(BinOp::Mul, c(2), c(3))),
                Stmt::If(
                    bin(BinOp::Lt, c(1), c(0)),
                    vec![Stmt::Assign(1, c(100))],
                    vec![],
                ),
            ],
            ret: bin(BinOp::Add, v(1), v(0)),
        };
        let mut f = lower_prog(&p);
        let d = compute_dom(&f);
        to_ssa(&mut f, &d);
        let st = optimise(&mut f);
        check_ssa(&f);
        assert!(st.folds >= 2 && st.branches_folded >= 1, "{st:?}");
        assert!(f.count_insts() <= 1, "only `6 + n` is left:\n{f}");
        for n in [-4, 0, 9] {
            assert_eq!(interp(&f, &[n]), eval_prog(&p, &[n]));
        }
    }
}
