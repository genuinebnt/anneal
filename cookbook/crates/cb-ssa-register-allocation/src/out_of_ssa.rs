//! Out of SSA: replace each phi with copies on the incoming edges. The two classic bugs live here, and both are
//! reproduced by the checks with a naive lowering:
//!
//! - The SWAP problem: the phis of one block are PARALLEL copies. Emitting `a = b; b = a` in order loses a value. The
//!   fix is to sequentialise the parallel copy, breaking cycles with a temporary.
//! - The LOST-COPY problem: a copy placed at the end of a block that also branches elsewhere clobbers a value the other
//!   path still needs. The fix is to split critical edges, so the copy lives on its own edge block.

use crate::ir::{Func, Inst, Opnd, Rhs, Term, Var};

/// Turns a PARALLEL copy (all right-hand sides read before any write) into an ordered list. A copy can go once nobody
/// still needs its destination; if only cycles remain (swap!), save one destination in a fresh temporary to break it.
pub(crate) fn sequentialise(
    copies: Vec<(Var, Opnd)>,
    fresh: &mut impl FnMut() -> Var,
) -> (Vec<(Var, Opnd)>, usize) {
    let mut pending: Vec<(Var, Opnd)> = copies
        .into_iter()
        .filter(|&(d, s)| s != Opnd::Var(d))
        .collect();
    let (mut out, mut cycles) = (vec![], 0);
    while !pending.is_empty() {
        let free = pending
            .iter()
            .position(|&(d, _)| !pending.iter().any(|&(_, s)| s == Opnd::Var(d)));
        if let Some(i) = free {
            out.push(pending.remove(i));
        } else {
            let d = pending[0].0;
            let t = fresh();
            out.push((t, Opnd::Var(d)));
            for cp in pending.iter_mut().filter(|cp| cp.1 == Opnd::Var(d)) {
                cp.1 = Opnd::Var(t);
            }
            cycles += 1;
        }
    }
    (out, cycles)
}

#[derive(Clone, Copy)]
pub(crate) struct LowerOpts {
    pub(crate) split_critical: bool,
    pub(crate) parallel: bool,
}
pub(crate) const CORRECT: LowerOpts = LowerOpts {
    split_critical: true,
    parallel: true,
};

#[derive(Default, Debug)]
pub struct LowerStats {
    /// Critical edges split so a copy has its own block.
    pub edges_split: usize,
    /// Copy cycles broken with a temporary.
    pub cycles_broken: usize,
    /// Copies emitted for the phis.
    pub copies: usize,
}

pub(crate) fn lower_phis(f: &mut Func, o: LowerOpts) -> LowerStats {
    let mut st = LowerStats::default();
    let preds = f.preds();
    let nblocks = f.blocks.len();
    for (b, b_preds) in preds.iter().enumerate().take(nblocks) {
        if f.blocks[b].phis.is_empty() {
            continue;
        }
        for &p in b_preds {
            let mut edge = p;
            if o.split_critical && f.blocks[p].term.succs().len() > 1 {
                // Critical edge: p has several successors AND b has several predecessors. Give it its own block.
                let n = f.new_block();
                f.blocks[n].term = Term::Jump(b);
                f.blocks[p].term.retarget(b, n);
                for ph in f.blocks[b].phis.iter_mut() {
                    ph.args
                        .iter_mut()
                        .filter(|a| a.0 == p)
                        .for_each(|a| a.0 = n);
                }
                st.edges_split += 1;
                edge = n;
            }
            let copies: Vec<(Var, Opnd)> = f.blocks[b]
                .phis
                .iter()
                .map(|ph| (ph.dst, ph.args.iter().find(|a| a.0 == edge).unwrap().1))
                .collect();
            let seq = if o.parallel {
                let (s, cyc) = sequentialise(copies, &mut || {
                    let n = f.names.len();
                    f.new_var(format!("pc{n}"), None)
                });
                st.cycles_broken += cyc;
                s
            } else {
                copies
                    .into_iter()
                    .filter(|&(d, s)| s != Opnd::Var(d))
                    .collect() // naive: phi order, one by one
            };
            st.copies += seq.len();
            for (d, s) in seq {
                f.blocks[edge].insts.push(Inst::Def(d, Rhs::Copy(s)));
            }
        }
        f.blocks[b].phis.clear();
    }
    st
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interp::val;

    fn run(copies: Vec<(Var, Opnd)>) -> (Vec<i64>, usize) {
        let mut next = 10;
        let (seq, cycles) = sequentialise(copies, &mut || {
            next += 1;
            next - 1
        });
        let mut env: Vec<i64> = (0..12).map(|i| 100 + i).collect();
        for (d, s) in seq {
            env[d] = val(&env, s);
        }
        (env, cycles)
    }

    #[test]
    fn a_swap_needs_one_temporary() {
        let (env, cycles) = run(vec![(0, Opnd::Var(1)), (1, Opnd::Var(0))]);
        assert_eq!((env[0], env[1]), (101, 100));
        assert_eq!(cycles, 1);
    }

    #[test]
    fn a_chain_is_ordered_without_a_temporary() {
        // a = b; b = c: emitting them in this order is right, the reverse would copy c into a
        let (env, cycles) = run(vec![(0, Opnd::Var(1)), (1, Opnd::Var(2))]);
        assert_eq!((env[0], env[1]), (101, 102));
        assert_eq!(cycles, 0);
    }
}
