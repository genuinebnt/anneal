//! The intermediate representation every later stage works on: three-address instructions in basic blocks, each block
//! ending in a jump, a branch or a return. A block may start with phi nodes. Variables are plain indices (`Var`), and
//! `Func` remembers which source variable each one came from, so SSA versions print as `v2.3`.

use std::fmt;

pub(crate) type Var = usize;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) enum Opnd {
    Const(i64),
    Var(Var),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum BinOp {
    Add,
    Sub,
    Mul,
    Lt,
    Le,
    Eq,
    Ne,
}

impl BinOp {
    pub(crate) fn name(self) -> &'static str {
        match self {
            BinOp::Add => "add",
            BinOp::Sub => "sub",
            BinOp::Mul => "mul",
            BinOp::Lt => "lt",
            BinOp::Le => "le",
            BinOp::Eq => "eq",
            BinOp::Ne => "ne",
        }
    }
    fn sym(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
        }
    }
    /// Wrapping arithmetic so random programs never trap and folding agrees with execution.
    pub(crate) fn eval(self, a: i64, b: i64) -> i64 {
        match self {
            BinOp::Add => a.wrapping_add(b),
            BinOp::Sub => a.wrapping_sub(b),
            BinOp::Mul => a.wrapping_mul(b),
            BinOp::Lt => (a < b) as i64,
            BinOp::Le => (a <= b) as i64,
            BinOp::Eq => (a == b) as i64,
            BinOp::Ne => (a != b) as i64,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Rhs {
    Copy(Opnd),
    Bin(BinOp, Opnd, Opnd),
    Load(usize), // from a stack slot (introduced by spilling)
}

#[derive(Clone, Debug)]
pub(crate) enum Inst {
    Def(Var, Rhs),
    Store(usize, Opnd),
}

#[derive(Clone, Debug)]
pub(crate) struct Phi {
    pub(crate) dst: Var,
    pub(crate) args: Vec<(usize, Opnd)>, // (predecessor block, incoming value)
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Term {
    Jump(usize),
    Branch(Opnd, usize, usize),
    Ret(Opnd),
}

#[derive(Clone, Debug)]
pub(crate) struct Block {
    pub(crate) phis: Vec<Phi>,
    pub(crate) insts: Vec<Inst>,
    pub(crate) term: Term,
}

#[derive(Clone)]
pub(crate) struct Func {
    pub(crate) blocks: Vec<Block>,
    pub(crate) params: Vec<Var>,
    pub(crate) names: Vec<String>,
    pub(crate) orig: Vec<Var>, // pre-SSA variable each version came from
    pub(crate) nslots: usize,
}

pub(crate) fn var_of(o: Opnd) -> Option<Var> {
    match o {
        Opnd::Var(v) => Some(v),
        Opnd::Const(_) => None,
    }
}

impl Rhs {
    fn operands_mut(&mut self) -> Vec<&mut Opnd> {
        match self {
            Rhs::Copy(a) => vec![a],
            Rhs::Bin(_, a, b) => vec![a, b],
            Rhs::Load(_) => vec![],
        }
    }
}
impl Inst {
    pub(crate) fn operands_mut(&mut self) -> Vec<&mut Opnd> {
        match self {
            Inst::Def(_, r) => r.operands_mut(),
            Inst::Store(_, o) => vec![o],
        }
    }
    pub(crate) fn def(&self) -> Option<Var> {
        match self {
            Inst::Def(d, _) => Some(*d),
            Inst::Store(..) => None,
        }
    }
    pub(crate) fn uses(&self) -> Vec<Var> {
        match self {
            Inst::Def(_, Rhs::Copy(a)) => var_of(*a).into_iter().collect(),
            Inst::Def(_, Rhs::Bin(_, a, b)) => [*a, *b].into_iter().filter_map(var_of).collect(),
            Inst::Def(_, Rhs::Load(_)) => vec![],
            Inst::Store(_, o) => var_of(*o).into_iter().collect(),
        }
    }
}
impl Term {
    pub(crate) fn succs(&self) -> Vec<usize> {
        match *self {
            Term::Jump(t) => vec![t],
            Term::Branch(_, t, e) => vec![t, e],
            Term::Ret(_) => vec![],
        }
    }
    pub(crate) fn operands_mut(&mut self) -> Vec<&mut Opnd> {
        match self {
            Term::Jump(_) => vec![],
            Term::Branch(c, ..) => vec![c],
            Term::Ret(o) => vec![o],
        }
    }
    pub(crate) fn uses(&self) -> Vec<Var> {
        match *self {
            Term::Branch(c, ..) => var_of(c).into_iter().collect(),
            Term::Ret(o) => var_of(o).into_iter().collect(),
            Term::Jump(_) => vec![],
        }
    }
    pub(crate) fn retarget(&mut self, from: usize, to: usize) {
        match self {
            Term::Jump(t) if *t == from => *t = to,
            Term::Branch(_, t, e) => {
                if *t == from {
                    *t = to;
                }
                if *e == from {
                    *e = to;
                }
            }
            _ => {}
        }
    }
}

impl Func {
    pub(crate) fn new_var(&mut self, name: String, orig: Option<Var>) -> Var {
        let v = self.names.len();
        self.names.push(name);
        self.orig.push(orig.unwrap_or(v));
        v
    }
    pub(crate) fn new_block(&mut self) -> usize {
        self.blocks.push(Block {
            phis: vec![],
            insts: vec![],
            term: Term::Ret(Opnd::Const(0)),
        });
        self.blocks.len() - 1
    }
    pub(crate) fn preds(&self) -> Vec<Vec<usize>> {
        let mut p = vec![vec![]; self.blocks.len()];
        for (b, blk) in self.blocks.iter().enumerate() {
            for s in blk.term.succs() {
                if !p[s].contains(&b) {
                    p[s].push(b);
                }
            }
        }
        p
    }
    fn show(&self, o: Opnd) -> String {
        match o {
            Opnd::Const(c) => c.to_string(),
            Opnd::Var(v) => self.names[v].clone(),
        }
    }
    pub(crate) fn count_insts(&self) -> usize {
        self.blocks
            .iter()
            .map(|b| b.insts.len() + b.phis.len())
            .sum()
    }
}

impl fmt::Display for Func {
    fn fmt(&self, w: &mut fmt::Formatter) -> fmt::Result {
        let params: Vec<_> = self.params.iter().map(|&p| self.names[p].clone()).collect();
        writeln!(w, "fn({})", params.join(", "))?;
        for (b, blk) in self.blocks.iter().enumerate() {
            writeln!(w, "  b{b}:")?;
            for ph in &blk.phis {
                let args: Vec<_> = ph
                    .args
                    .iter()
                    .map(|&(p, o)| format!("b{p}:{}", self.show(o)))
                    .collect();
                writeln!(w, "    {} = phi({})", self.names[ph.dst], args.join(", "))?;
            }
            for i in &blk.insts {
                match i {
                    Inst::Def(d, Rhs::Copy(a)) => {
                        writeln!(w, "    {} = {}", self.names[*d], self.show(*a))?
                    }
                    Inst::Def(d, Rhs::Bin(op, a, c)) => writeln!(
                        w,
                        "    {} = {} {} {}",
                        self.names[*d],
                        self.show(*a),
                        op.sym(),
                        self.show(*c)
                    )?,
                    Inst::Def(d, Rhs::Load(s)) => {
                        writeln!(w, "    {} = load slot{s}", self.names[*d])?
                    }
                    Inst::Store(s, o) => writeln!(w, "    store slot{s}, {}", self.show(*o))?,
                }
            }
            match blk.term {
                Term::Jump(t) => writeln!(w, "    jump b{t}")?,
                Term::Branch(c, t, e) => writeln!(w, "    br {}, b{t}, b{e}", self.show(c))?,
                Term::Ret(o) => writeln!(w, "    ret {}", self.show(o))?,
            }
        }
        Ok(())
    }
}
