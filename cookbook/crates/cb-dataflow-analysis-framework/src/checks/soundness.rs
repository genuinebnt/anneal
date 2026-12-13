//! The oracle: a concrete interpreter that records every step, and one check per analysis that the concrete state
//! at each executed program point lies inside the abstract fact.

use crate::analyses::{Cp, CpEnv, ExprInfo, ReachingDefs, SignEnv, mask, sign_bit};
use crate::ir::{Cfg, Expr, Instr, Item, NV, Opnd, Term, apply};

pub(crate) struct Step {
    b: usize,
    k: usize,
    regs: [i64; NV],
}
pub(crate) struct Trace {
    pub(crate) steps: Vec<Step>,
    done: bool, // reached `ret` (false = fuel ran out)
}
fn val(regs: &[i64; NV], o: Opnd) -> i64 {
    match o {
        Opnd::V(v) => regs[v],
        Opnd::I(k) => k,
    }
}
pub(crate) fn run(cfg: &Cfg, inputs: &[i64], fuel: usize) -> Trace {
    let mut regs = [0i64; NV];
    let (mut b, mut k, mut next_in) = (0usize, 0usize, 0usize);
    let mut steps = vec![];
    while steps.len() < fuel {
        steps.push(Step { b, k, regs });
        match cfg.item(b, k) {
            Item::I(ins) => {
                match *ins {
                    Instr::Const(d, c) => regs[d] = c,
                    Instr::Copy(d, s) => regs[d] = regs[s],
                    Instr::Bin(d, op, x, y) => regs[d] = apply(op, val(&regs, x), val(&regs, y)),
                    Instr::Input(d) => {
                        regs[d] = inputs[next_in % inputs.len()];
                        next_in += 1;
                    }
                }
                k += 1;
            }
            Item::T(t) => match *t {
                Term::Jump(n) => (b, k) = (n, 0),
                Term::Br(v, t1, t2) => (b, k) = (if regs[v] != 0 { t1 } else { t2 }, 0),
                Term::Ret(_) => return Trace { steps, done: true },
            },
        }
    }
    Trace { steps, done: false }
}

/// last_def[v] (a definition id) must be inside the reaching set at every step.
pub(crate) fn check_rd(rd: &ReachingDefs, pf: &[Vec<u64>], tr: &Trace, cfg: &Cfg) -> bool {
    let mut last: [usize; NV] = std::array::from_fn(|v| v);
    for s in &tr.steps {
        if (0..NV).any(|v| pf[s.b][s.k] >> last[v] & 1 == 0) {
            return false;
        }
        if let Item::I(i) = cfg.item(s.b, s.k) {
            last[i.def()] = rd.id[&(s.b, s.k)];
        }
    }
    true
}

/// Backward scan of the trace: the set of variables read before being redefined must be a subset of the live set.
pub(crate) fn check_live(pf: &[Vec<u64>], tr: &Trace, cfg: &Cfg) -> bool {
    let mut need = 0u64;
    for s in tr.steps.iter().rev() {
        let it = cfg.item(s.b, s.k);
        if let Some(d) = it.def() {
            need &= !(1 << d);
        }
        need |= mask(&it.uses());
        if need & !pf[s.b][s.k] != 0 {
            return false;
        }
    }
    true
}
fn expr_vals(regs: &[i64; NV], e: &Expr) -> (i64, i64) {
    (val(regs, e.1), val(regs, e.2))
}

/// Available: every expression in the set was evaluated earlier on this path and the operands still hold the same VALUES.
pub(crate) fn check_avail(info: &ExprInfo, pf: &[Vec<u64>], tr: &Trace, cfg: &Cfg) -> bool {
    let mut last: Vec<Option<(i64, i64)>> = vec![None; info.exprs.len()];
    for s in &tr.steps {
        let f = pf[s.b][s.k];
        for (i, e) in info.exprs.iter().enumerate() {
            if f >> i & 1 == 1 && last[i] != Some(expr_vals(&s.regs, e)) {
                return false;
            }
        }
        if let Item::I(ins) = cfg.item(s.b, s.k)
            && let Some(e) = ins.expr()
        {
            last[info.idx[&e]] = Some(expr_vals(&s.regs, &e));
        }
    }
    true
}

/// Very busy (only meaningful when the run reached `ret`): every expression in the set is evaluated later with the same operand values.
pub(crate) fn check_busy(info: &ExprInfo, pf: &[Vec<u64>], tr: &Trace, cfg: &Cfg) -> bool {
    if !tr.done {
        return true;
    }
    for (t, s) in tr.steps.iter().enumerate() {
        let f = pf[s.b][s.k];
        for (i, e) in info.exprs.iter().enumerate() {
            if f >> i & 1 == 0 {
                continue;
            }
            let want = expr_vals(&s.regs, e);
            let later = tr.steps[t..].iter().any(|u| {
                matches!(cfg.item(u.b, u.k), Item::I(ins) if ins.expr() == Some(*e))
                    && expr_vals(&u.regs, e) == want
            });
            if !later {
                return false;
            }
        }
    }
    true
}
pub(crate) fn check_cp(pf: &[Vec<CpEnv>], tr: &Trace) -> bool {
    tr.steps.iter().all(|s| {
        (0..NV).all(|v| match pf[s.b][s.k][v] {
            Cp::Bot => false, // analysis claims this point is unreachable, yet we are here
            Cp::C(c) => c == s.regs[v],
            Cp::Top => true,
        })
    })
}
pub(crate) fn check_sign(pf: &[Vec<SignEnv>], tr: &Trace) -> bool {
    tr.steps
        .iter()
        .all(|s| (0..NV).all(|v| pf[s.b][s.k][v] & sign_bit(s.regs[v]) != 0))
}
