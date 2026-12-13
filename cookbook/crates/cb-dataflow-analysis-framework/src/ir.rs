//! The IR: four variables `a` to `d`, instructions, terminators and blocks. A block's items are its instructions
//! followed by its terminator, and a program point sits just before each item. Arithmetic saturates, so sign and
//! constant facts stay simple.

use std::collections::BTreeSet;
pub(crate) const NV: usize = 4; // variables a..d
pub(crate) type Var = usize;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub(crate) enum Opnd {
    V(Var),
    I(i64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub(crate) enum Op {
    Add,
    Sub,
    Mul,
}
pub(crate) type Expr = (Op, Opnd, Opnd);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Instr {
    Const(Var, i64),
    Copy(Var, Var),
    Bin(Var, Op, Opnd, Opnd),
    Input(Var),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Term {
    Jump(usize),
    Br(Var, usize, usize), // nonzero -> first target
    Ret(Var),
}

#[derive(Clone, Debug)]
pub(crate) struct Block {
    pub(crate) instrs: Vec<Instr>,
    pub(crate) term: Term,
}

#[derive(Clone, Debug)]
pub(crate) struct Cfg {
    pub(crate) blocks: Vec<Block>,
}

#[derive(Clone, Copy)]
pub(crate) enum Item<'a> {
    I(&'a Instr),
    T(&'a Term),
}

pub(crate) fn apply(op: Op, a: i64, b: i64) -> i64 {
    match op {
        Op::Add => a.saturating_add(b),
        Op::Sub => a.saturating_sub(b),
        Op::Mul => a.saturating_mul(b),
    }
}
fn opnd_vars(o: Opnd) -> Option<Var> {
    if let Opnd::V(v) = o { Some(v) } else { None }
}
pub(crate) fn expr_vars(e: &Expr) -> Vec<Var> {
    [e.1, e.2].iter().filter_map(|o| opnd_vars(*o)).collect()
}

impl Instr {
    pub(crate) fn def(&self) -> Var {
        match *self {
            Instr::Const(d, _) | Instr::Copy(d, _) | Instr::Bin(d, ..) | Instr::Input(d) => d,
        }
    }
    pub(crate) fn uses(&self) -> Vec<Var> {
        match *self {
            Instr::Const(..) | Instr::Input(_) => vec![],
            Instr::Copy(_, s) => vec![s],
            Instr::Bin(_, _, a, b) => [a, b].iter().filter_map(|o| opnd_vars(*o)).collect(),
        }
    }
    pub(crate) fn expr(&self) -> Option<Expr> {
        if let Instr::Bin(_, op, a, b) = *self {
            Some((op, a, b))
        } else {
            None
        }
    }
}

impl Term {
    pub(crate) fn uses(&self) -> Vec<Var> {
        match *self {
            Term::Jump(_) => vec![],
            Term::Br(v, ..) | Term::Ret(v) => vec![v],
        }
    }
    fn succs(&self) -> Vec<usize> {
        match *self {
            Term::Jump(t) => vec![t],
            Term::Br(_, a, b) => vec![a, b],
            Term::Ret(_) => vec![],
        }
    }
}

impl Item<'_> {
    pub(crate) fn def(&self) -> Option<Var> {
        if let Item::I(i) = self {
            Some(i.def())
        } else {
            None
        }
    }
    pub(crate) fn uses(&self) -> Vec<Var> {
        match self {
            Item::I(i) => i.uses(),
            Item::T(t) => t.uses(),
        }
    }
}

impl Cfg {
    pub(crate) fn n(&self) -> usize {
        self.blocks.len()
    }
    /// Items of a block are its instructions followed by the terminator (index `instrs.len()`).
    pub(crate) fn items(&self, b: usize) -> usize {
        self.blocks[b].instrs.len() + 1
    }
    pub(crate) fn item(&self, b: usize, k: usize) -> Item<'_> {
        let blk = &self.blocks[b];
        if k < blk.instrs.len() {
            Item::I(&blk.instrs[k])
        } else {
            Item::T(&blk.term)
        }
    }
    pub(crate) fn succs(&self, b: usize) -> Vec<usize> {
        self.blocks[b].term.succs()
    }
    pub(crate) fn preds_all(&self) -> Vec<Vec<usize>> {
        let mut p = vec![vec![]; self.n()];
        for b in 0..self.n() {
            for s in self.succs(b) {
                if !p[s].contains(&b) {
                    p[s].push(b);
                }
            }
        }
        p
    }
    pub(crate) fn all_exprs(&self) -> Vec<Expr> {
        let mut seen = BTreeSet::new();
        for b in &self.blocks {
            for i in &b.instrs {
                if let Some(e) = i.expr() {
                    seen.insert(e);
                }
            }
        }
        seen.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_saturates_instead_of_wrapping() {
        assert_eq!(apply(Op::Add, i64::MAX, 1), i64::MAX);
        assert_eq!(apply(Op::Mul, i64::MIN, 2), i64::MIN);
    }

    #[test]
    fn a_block_has_one_more_item_than_instructions() {
        let cfg = Cfg {
            blocks: vec![Block {
                instrs: vec![Instr::Const(0, 1), Instr::Copy(1, 0)],
                term: Term::Br(1, 0, 0),
            }],
        };
        assert_eq!(cfg.items(0), 3);
        assert!(matches!(cfg.item(0, 2), Item::T(_)));
        // both branch targets are block 0, but it is listed as its own predecessor once
        assert_eq!(cfg.preds_all(), vec![vec![0]]);
    }
}
