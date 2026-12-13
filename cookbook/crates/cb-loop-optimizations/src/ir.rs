//! The IR: registers hold i64, three arrays of 16 cells, and blocks that end in `Jmp`, `Br` or `Ret`. `Load` and
//! `Store` are UNCHECKED; the front end emits an explicit `Check(idx, arr)` that traps, so a bounds check is an
//! instruction the passes can see and move. Each instruction has a cost: Mul 3, Load and Store 2, the rest 1.

pub(crate) type Reg = usize;
pub(crate) const ALEN: i64 = 16;
pub(crate) const NARR: usize = 3;
pub(crate) const FUEL: u64 = 3_000_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum BOp {
    Add,
    Sub,
    Mul,
    And,
    Lt,
    Eq,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ins {
    Const(Reg, i64),
    Bin(Reg, BOp, Reg, Reg),
    Mov(Reg, Reg),
    Load(Reg, usize, Reg),
    Store(usize, Reg, Reg),
    Check(Reg, usize),
    CheckRange(Reg, Reg, usize),
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Term {
    Jmp(usize),
    Br(Reg, usize, usize),
    Ret(Reg),
}
#[derive(Clone, Debug)]
pub(crate) struct Block {
    pub(crate) ins: Vec<Ins>,
    pub(crate) term: Term,
}
#[derive(Clone, Debug)]
pub(crate) struct Func {
    pub(crate) blocks: Vec<Block>,
    pub(crate) nregs: usize,
}
impl Ins {
    pub(crate) fn def(&self) -> Option<Reg> {
        match *self {
            Ins::Const(d, _) | Ins::Bin(d, ..) | Ins::Mov(d, _) | Ins::Load(d, ..) => Some(d),
            _ => None,
        }
    }
    pub(crate) fn uses(&self) -> Vec<Reg> {
        match *self {
            Ins::Const(..) => vec![],
            Ins::Bin(_, _, a, b) => vec![a, b],
            Ins::Mov(_, a) => vec![a],
            Ins::Load(_, _, i) => vec![i],
            Ins::Store(_, i, v) => vec![i, v],
            Ins::Check(i, _) => vec![i],
            Ins::CheckRange(l, h, _) => vec![l, h],
        }
    }
    pub(crate) fn cost(&self) -> u64 {
        match self {
            Ins::Bin(_, BOp::Mul, ..) => 3,
            Ins::Load(..) | Ins::Store(..) => 2,
            _ => 1,
        }
    }
    pub(crate) fn is_pure(&self) -> bool {
        matches!(self, Ins::Const(..) | Ins::Bin(..) | Ins::Mov(..))
    }
}
impl Term {
    pub(crate) fn succs(&self) -> Vec<usize> {
        match *self {
            Term::Jmp(t) => vec![t],
            Term::Br(_, t, e) => vec![t, e],
            Term::Ret(_) => vec![],
        }
    }
    pub(crate) fn uses(&self) -> Vec<Reg> {
        match *self {
            Term::Br(c, ..) => vec![c],
            Term::Ret(r) => vec![r],
            Term::Jmp(_) => vec![],
        }
    }
    pub(crate) fn retarget(&mut self, from: usize, to: usize) {
        match self {
            Term::Jmp(t) if *t == from => *t = to,
            Term::Br(_, t, e) => {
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
    pub(crate) fn fresh(&mut self) -> Reg {
        self.nregs += 1;
        self.nregs - 1
    }
    pub(crate) fn succ_lists(&self) -> Vec<Vec<usize>> {
        self.blocks.iter().map(|b| b.term.succs()).collect()
    }
    pub(crate) fn dump(&self) -> String {
        let mut s = String::new();
        for (i, b) in self.blocks.iter().enumerate() {
            s += &format!("  b{i}:\n");
            for ins in &b.ins {
                s += &format!(
                    "      {}\n",
                    match ins {
                        Ins::Const(d, c) => format!("r{d} = {c}"),
                        Ins::Bin(d, op, a, b) => format!("r{d} = r{a} {op:?} r{b}"),
                        Ins::Mov(d, a) => format!("r{d} = r{a}"),
                        Ins::Load(d, a, i) => format!("r{d} = A{a}[r{i}]"),
                        Ins::Store(a, i, v) => format!("A{a}[r{i}] = r{v}"),
                        Ins::Check(i, a) => format!("check r{i} < len(A{a})"),
                        Ins::CheckRange(l, h, a) => format!("checkrange [r{l}, r{h}) in A{a}"),
                    }
                );
            }
            s += &format!("      {:?}\n", b.term);
        }
        s
    }
}
