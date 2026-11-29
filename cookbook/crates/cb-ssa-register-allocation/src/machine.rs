//! Machine code for a K-register machine, and a tiny emulator that runs it. Spilled values live in stack slots
//! (`ld`/`st`), and a move whose source and destination got the same register is left out.

use std::collections::HashMap;
use std::fmt;

use crate::dom::rpo_order;
use crate::ir::{BinOp, Inst, Opnd, Rhs, Term};
use crate::regalloc::Allocated;

#[derive(Clone, Copy, Debug)]
pub(crate) enum MOp {
    R(usize),
    I(i64),
}
#[derive(Clone, Debug)]
pub(crate) enum MInst {
    Mov(usize, MOp),
    Bin(BinOp, usize, MOp, MOp),
    Ld(usize, usize),
    St(usize, MOp),
    Jmp(usize),
    Bnz(MOp, usize),
    Ret(MOp),
}
pub(crate) struct MCode {
    pub(crate) insts: Vec<MInst>,
    label_pc: Vec<usize>, // block id -> pc
    layout: Vec<usize>,
    param_regs: Vec<Option<usize>>,
    k: usize,
    nslots: usize,
    pub(crate) elided_moves: usize,
}

pub(crate) fn emit_machine(a: &Allocated, k: usize) -> MCode {
    let f = &a.func;
    let layout = rpo_order(f);
    let mop = |o: Opnd| match o {
        Opnd::Const(c) => MOp::I(c),
        Opnd::Var(x) => MOp::R(a.reg[x]),
    };
    let (mut insts, mut label_pc, mut elided) = (vec![], vec![0; f.blocks.len()], 0);
    for (i, &b) in layout.iter().enumerate() {
        label_pc[b] = insts.len();
        for inst in &f.blocks[b].insts {
            match inst {
                Inst::Def(d, Rhs::Copy(Opnd::Var(s))) if a.reg[*d] == a.reg[*s] => elided += 1, // coalesced
                Inst::Def(d, Rhs::Copy(o)) => insts.push(MInst::Mov(a.reg[*d], mop(*o))),
                Inst::Def(d, Rhs::Bin(op, x, y)) => {
                    insts.push(MInst::Bin(*op, a.reg[*d], mop(*x), mop(*y)))
                }
                Inst::Def(d, Rhs::Load(s)) => insts.push(MInst::Ld(a.reg[*d], *s)),
                Inst::Store(s, o) => insts.push(MInst::St(*s, mop(*o))),
            }
        }
        let next = layout.get(i + 1).copied();
        match f.blocks[b].term {
            Term::Jump(t) => {
                if next != Some(t) {
                    insts.push(MInst::Jmp(t));
                }
            }
            Term::Branch(cnd, t, e) => {
                insts.push(MInst::Bnz(mop(cnd), t));
                if next != Some(e) {
                    insts.push(MInst::Jmp(e));
                }
            }
            Term::Ret(o) => insts.push(MInst::Ret(mop(o))),
        }
    }
    let param_regs = f
        .params
        .iter()
        .map(|&p| Some(a.reg[p]).filter(|&r| r != usize::MAX))
        .collect();
    MCode {
        insts,
        label_pc,
        layout,
        param_regs,
        k,
        nslots: f.nslots,
        elided_moves: elided,
    }
}

pub(crate) fn run_machine(m: &MCode, args: &[i64]) -> i64 {
    let mut regs = vec![0i64; m.k];
    let mut slots = vec![0i64; m.nslots];
    for (r, a) in m.param_regs.iter().zip(args) {
        if let Some(r) = r {
            regs[*r] = *a;
        }
    }
    let rd = |regs: &[i64], o: MOp| match o {
        MOp::R(r) => regs[r],
        MOp::I(c) => c,
    };
    let (mut pc, mut steps) = (0, 0u64);
    loop {
        steps += 1;
        assert!(steps < 20_000_000, "machine ran away");
        match &m.insts[pc] {
            MInst::Mov(d, o) => regs[*d] = rd(&regs, *o),
            MInst::Bin(op, d, a, b) => regs[*d] = op.eval(rd(&regs, *a), rd(&regs, *b)),
            MInst::Ld(d, s) => regs[*d] = slots[*s],
            MInst::St(s, o) => slots[*s] = rd(&regs, *o),
            MInst::Jmp(t) => {
                pc = m.label_pc[*t];
                continue;
            }
            MInst::Bnz(o, t) => {
                if rd(&regs, *o) != 0 {
                    pc = m.label_pc[*t];
                    continue;
                }
            }
            MInst::Ret(o) => return rd(&regs, *o),
        }
        pc += 1;
    }
}

impl fmt::Display for MOp {
    fn fmt(&self, w: &mut fmt::Formatter) -> fmt::Result {
        match self {
            MOp::R(r) => write!(w, "r{r}"),
            MOp::I(c) => write!(w, "#{c}"),
        }
    }
}
impl fmt::Display for MCode {
    fn fmt(&self, w: &mut fmt::Formatter) -> fmt::Result {
        let labels: HashMap<usize, usize> =
            self.layout.iter().map(|&b| (self.label_pc[b], b)).collect();
        for (pc, i) in self.insts.iter().enumerate() {
            if let Some(b) = labels.get(&pc) {
                writeln!(w, ".L{b}:")?;
            }
            match i {
                MInst::Mov(d, o) => writeln!(w, "    mov r{d}, {o}")?,
                MInst::Bin(op, d, a, b) => writeln!(w, "    {} r{d}, {a}, {b}", op.name())?,
                MInst::Ld(d, s) => writeln!(w, "    ld  r{d}, [sp+{s}]")?,
                MInst::St(s, o) => writeln!(w, "    st  [sp+{s}], {o}")?,
                MInst::Jmp(t) => writeln!(w, "    jmp .L{t}")?,
                MInst::Bnz(o, t) => writeln!(w, "    bnz {o}, .L{t}")?,
                MInst::Ret(o) => writeln!(w, "    ret {o}")?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dom::compute_dom;
    use crate::opt::optimise;
    use crate::out_of_ssa::{CORRECT, lower_phis};
    use crate::regalloc::{Strategy, allocate};
    use crate::source::tests::sum_to;
    use crate::source::{eval_prog, lower_prog};
    use crate::ssa::to_ssa;

    #[test]
    fn machine_code_computes_what_the_source_does() {
        let mut f = lower_prog(&sum_to());
        let d = compute_dom(&f);
        to_ssa(&mut f, &d);
        optimise(&mut f);
        lower_phis(&mut f, CORRECT);
        for k in [3, 6] {
            let m = emit_machine(&allocate(&f, k, Strategy::LinearScan), k);
            assert!(m.to_string().contains("ret"), "{m}");
            for n in -1..8 {
                assert_eq!(run_machine(&m, &[n]), eval_prog(&sum_to(), &[n]));
            }
        }
    }
}
