//! The language under analysis: four 32-bit variables, `+ - * /`, a read-only table, a write-only output buffer,
//! `if` and `while`. Every operation, load and store has a SITE id, so each check and each observed value has a stable
//! name. [`B`] hands out the ids.

use std::collections::HashSet;

pub(crate) const I32MIN: i64 = i32::MIN as i64;
pub(crate) const I32MAX: i64 = i32::MAX as i64;
pub(crate) const NV: usize = 4; // v0,v1 are inputs; v2,v3 start at 0
pub(crate) const TABLE_LEN: i64 = 8; // read-only table, every entry in [0,9]
pub(crate) const OUT_LEN: i64 = 8; // write-only output buffer

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Op {
    Add,
    Sub,
    Mul,
    Div,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Cmp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}
impl Cmp {
    pub(crate) fn negate(self) -> Cmp {
        match self {
            Cmp::Lt => Cmp::Ge,
            Cmp::Le => Cmp::Gt,
            Cmp::Gt => Cmp::Le,
            Cmp::Ge => Cmp::Lt,
            Cmp::Eq => Cmp::Ne,
            Cmp::Ne => Cmp::Eq,
        }
    }
    pub(crate) fn holds(self, a: i64, b: i64) -> bool {
        match self {
            Cmp::Lt => a < b,
            Cmp::Le => a <= b,
            Cmp::Gt => a > b,
            Cmp::Ge => a >= b,
            Cmp::Eq => a == b,
            Cmp::Ne => a != b,
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) enum Expr {
    Num(i64),
    Var(usize),
    Bin(usize, Op, Box<Expr>, Box<Expr>), // (site id, ...)
}
#[derive(Clone, Debug)]
pub(crate) struct Cond {
    pub(crate) op: Cmp,
    pub(crate) l: Expr,
    pub(crate) r: Expr,
}
#[derive(Clone, Debug)]
pub(crate) enum Stmt {
    Assign(usize, usize, Expr),
    Load(usize, usize, Expr), // var = TABLE[idx]
    Store(usize, Expr, Expr), // OUT[idx] = val
    If(Cond, Vec<Stmt>, Vec<Stmt>),
    While(Cond, Vec<Stmt>),
}
#[derive(Clone, Debug)]
pub(crate) struct Prog {
    pub(crate) stmts: Vec<Stmt>,
    pub(crate) ranges: [(i64, i64); 2],
}
impl Prog {
    /// A program, with the ranges its two inputs `v0` and `v1` take.
    pub(crate) fn new(stmts: Vec<Stmt>, ranges: [(i64, i64); 2]) -> Prog {
        Prog { stmts, ranges }
    }
}
/// The kind of run-time error a check guards against.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Chk {
    Ovf,
    Div,
    Oob,
}

/// Builder: hands out fresh site ids so every check and every observed value has a stable name.
#[derive(Default)]
pub(crate) struct B {
    next: usize,
}
impl B {
    fn site(&mut self) -> usize {
        self.next += 1;
        self.next - 1
    }
    pub(crate) fn bin(&mut self, op: Op, l: Expr, r: Expr) -> Expr {
        Expr::Bin(self.site(), op, Box::new(l), Box::new(r))
    }
    pub(crate) fn assign(&mut self, v: usize, e: Expr) -> Stmt {
        Stmt::Assign(self.site(), v, e)
    }
    pub(crate) fn load(&mut self, v: usize, idx: Expr) -> Stmt {
        Stmt::Load(self.site(), v, idx)
    }
    pub(crate) fn store(&mut self, idx: Expr, val: Expr) -> Stmt {
        Stmt::Store(self.site(), idx, val)
    }
}
pub(crate) fn num(k: i64) -> Expr {
    Expr::Num(k)
}
pub(crate) fn var(v: usize) -> Expr {
    Expr::Var(v)
}
pub(crate) fn cond(op: Cmp, l: Expr, r: Expr) -> Cond {
    Cond { op, l, r }
}

/// Every check a program contains (what a perfect analysis would have to prove).
pub(crate) fn all_checks(stmts: &[Stmt], out: &mut Vec<(usize, Chk)>) {
    fn expr(e: &Expr, out: &mut Vec<(usize, Chk)>) {
        if let Expr::Bin(s, op, l, r) = e {
            out.push((*s, Chk::Ovf));
            if *op == Op::Div {
                out.push((*s, Chk::Div));
            }
            expr(l, out);
            expr(r, out);
        }
    }
    for s in stmts {
        match s {
            Stmt::Assign(_, _, e) => expr(e, out),
            Stmt::Load(s, _, e) => {
                out.push((*s, Chk::Oob));
                expr(e, out)
            }
            Stmt::Store(s, i, v) => {
                out.push((*s, Chk::Oob));
                expr(i, out);
                expr(v, out)
            }
            Stmt::If(c, t, e) => {
                expr(&c.l, out);
                expr(&c.r, out);
                all_checks(t, out);
                all_checks(e, out)
            }
            Stmt::While(c, b) => {
                expr(&c.l, out);
                expr(&c.r, out);
                all_checks(b, out)
            }
        }
    }
}
pub(crate) fn collect_consts(stmts: &[Stmt], out: &mut HashSet<i64>) {
    fn expr(e: &Expr, out: &mut HashSet<i64>) {
        match e {
            Expr::Num(k) => {
                out.extend([*k - 1, *k, *k + 1]);
            }
            Expr::Var(_) => {}
            Expr::Bin(_, _, l, r) => {
                expr(l, out);
                expr(r, out)
            }
        }
    }
    for s in stmts {
        match s {
            Stmt::Assign(_, _, e) | Stmt::Load(_, _, e) => expr(e, out),
            Stmt::Store(_, i, v) => {
                expr(i, out);
                expr(v, out)
            }
            Stmt::If(c, t, e) => {
                expr(&c.l, out);
                expr(&c.r, out);
                collect_consts(t, out);
                collect_consts(e, out)
            }
            Stmt::While(c, b) => {
                expr(&c.l, out);
                expr(&c.r, out);
                collect_consts(b, out)
            }
        }
    }
}
