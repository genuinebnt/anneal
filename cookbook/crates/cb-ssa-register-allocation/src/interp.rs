//! The IR interpreter: the verification backbone. Every stage is checked by RUNNING its output on the same inputs and
//! comparing with the reference evaluator, not by looking at the code. It runs phi nodes too, as parallel copies on
//! the edge that was taken.

use crate::ir::{Func, Inst, Opnd, Rhs, Term, Var};

pub(crate) fn val(vars: &[i64], o: Opnd) -> i64 {
    match o {
        Opnd::Const(c) => c,
        Opnd::Var(v) => vars[v],
    }
}

/// Runs the IR in any of its forms (pre-SSA, SSA with phis, lowered, spilled). Phis are evaluated in parallel on entry.
pub(crate) fn interp(f: &Func, args: &[i64]) -> i64 {
    let mut vars = vec![0i64; f.names.len()];
    let mut slots = vec![0i64; f.nslots];
    for (p, a) in f.params.iter().zip(args) {
        vars[*p] = *a;
    }
    let (mut b, mut prev, mut steps) = (0usize, usize::MAX, 0u64);
    loop {
        let blk = &f.blocks[b];
        let incoming: Vec<(Var, i64)> = blk
            .phis
            .iter()
            .map(|ph| {
                let (_, o) = ph
                    .args
                    .iter()
                    .find(|(q, _)| *q == prev)
                    .expect("phi lacks an argument for the predecessor");
                (ph.dst, val(&vars, *o))
            })
            .collect();
        for (d, x) in incoming {
            vars[d] = x;
        }
        for i in &blk.insts {
            match i {
                Inst::Def(d, Rhs::Copy(a)) => vars[*d] = val(&vars, *a),
                Inst::Def(d, Rhs::Bin(op, a, c)) => {
                    vars[*d] = op.eval(val(&vars, *a), val(&vars, *c))
                }
                Inst::Def(d, Rhs::Load(s)) => vars[*d] = slots[*s],
                Inst::Store(s, o) => slots[*s] = val(&vars, *o),
            }
        }
        steps += blk.insts.len() as u64 + 1;
        assert!(steps < 5_000_000, "interpreter ran away");
        prev = b;
        match blk.term {
            Term::Jump(t) => b = t,
            Term::Branch(k, t, e) => b = if val(&vars, k) != 0 { t } else { e },
            Term::Ret(o) => return val(&vars, o),
        }
    }
}
