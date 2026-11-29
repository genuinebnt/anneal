//! The source language: a tiny structured language (assignments, `if`, `while`, one return value) with a reference
//! evaluator, and the lowering of its syntax tree to a control-flow graph of basic blocks.

use crate::ir::{BinOp, Func, Inst, Opnd, Rhs, Term, Var};

#[derive(Clone, Debug)]
pub(crate) enum Expr {
    Const(i64),
    Var(usize),
    Bin(BinOp, Box<Expr>, Box<Expr>),
}
#[derive(Clone, Debug)]
pub(crate) enum Stmt {
    Assign(usize, Expr),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
}
#[derive(Clone, Debug)]
pub(crate) struct Prog {
    pub(crate) nparams: usize,
    pub(crate) nvars: usize,
    pub(crate) body: Vec<Stmt>,
    pub(crate) ret: Expr,
}

pub(crate) fn bin(op: BinOp, a: Expr, b: Expr) -> Expr {
    Expr::Bin(op, Box::new(a), Box::new(b))
}
pub(crate) fn v(i: usize) -> Expr {
    Expr::Var(i)
}
pub(crate) fn c(x: i64) -> Expr {
    Expr::Const(x)
}

/// The oracle: a direct tree-walking evaluator of the source language.
fn eval_expr(e: &Expr, env: &[i64]) -> i64 {
    match e {
        Expr::Const(x) => *x,
        Expr::Var(i) => env[*i],
        Expr::Bin(op, a, b) => op.eval(eval_expr(a, env), eval_expr(b, env)),
    }
}
fn exec(ss: &[Stmt], env: &mut Vec<i64>) {
    for s in ss {
        match s {
            Stmt::Assign(d, e) => env[*d] = eval_expr(e, env),
            Stmt::If(cond, t, e) => exec(if eval_expr(cond, env) != 0 { t } else { e }, env),
            Stmt::While(cond, body) => {
                while eval_expr(cond, env) != 0 {
                    exec(body, env);
                }
            }
        }
    }
}
pub(crate) fn eval_prog(p: &Prog, args: &[i64]) -> i64 {
    let mut env = vec![0; p.nvars];
    env[..p.nparams].copy_from_slice(args);
    exec(&p.body, &mut env);
    eval_expr(&p.ret, &env)
}

struct Lowerer {
    f: Func,
    cur: usize,
}
impl Lowerer {
    fn emit(&mut self, i: Inst) {
        self.f.blocks[self.cur].insts.push(i);
    }
    fn temp(&mut self) -> Var {
        let n = self.f.names.len();
        self.f.new_var(format!("t{n}"), None)
    }
    fn expr(&mut self, e: &Expr) -> Opnd {
        match e {
            Expr::Const(x) => Opnd::Const(*x),
            Expr::Var(i) => Opnd::Var(*i),
            Expr::Bin(op, a, b) => {
                let (x, y) = (self.expr(a), self.expr(b));
                let t = self.temp();
                self.emit(Inst::Def(t, Rhs::Bin(*op, x, y)));
                Opnd::Var(t)
            }
        }
    }
    fn expr_into(&mut self, dst: Var, e: &Expr) {
        if let Expr::Bin(op, a, b) = e {
            let (x, y) = (self.expr(a), self.expr(b));
            self.emit(Inst::Def(dst, Rhs::Bin(*op, x, y)));
        } else {
            let o = self.expr(e);
            self.emit(Inst::Def(dst, Rhs::Copy(o)));
        }
    }
    fn set_term(&mut self, t: Term) {
        self.f.blocks[self.cur].term = t;
    }
    fn stmts(&mut self, ss: &[Stmt]) {
        for s in ss {
            match s {
                Stmt::Assign(d, e) => self.expr_into(*d, e),
                Stmt::If(cond, t, e) => {
                    let k = self.expr(cond);
                    let (bt, be, bj) = (self.f.new_block(), self.f.new_block(), self.f.new_block());
                    self.set_term(Term::Branch(k, bt, be));
                    self.cur = bt;
                    self.stmts(t);
                    self.set_term(Term::Jump(bj));
                    self.cur = be;
                    self.stmts(e);
                    self.set_term(Term::Jump(bj));
                    self.cur = bj;
                }
                Stmt::While(cond, body) => {
                    let (h, b, x) = (self.f.new_block(), self.f.new_block(), self.f.new_block());
                    self.set_term(Term::Jump(h));
                    self.cur = h;
                    let k = self.expr(cond);
                    self.set_term(Term::Branch(k, b, x));
                    self.cur = b;
                    self.stmts(body);
                    self.set_term(Term::Jump(h));
                    self.cur = x;
                }
            }
        }
    }
}

pub(crate) fn lower_prog(p: &Prog) -> Func {
    let names = (0..p.nvars)
        .map(|i| {
            if i < p.nparams {
                format!("p{i}")
            } else {
                format!("v{i}")
            }
        })
        .collect();
    let f = Func {
        blocks: vec![],
        params: (0..p.nparams).collect(),
        names,
        orig: (0..p.nvars).collect(),
        nslots: 0,
    };
    let mut l = Lowerer { f, cur: 0 };
    l.cur = l.f.new_block();
    l.stmts(&p.body);
    let r = l.expr(&p.ret);
    l.set_term(Term::Ret(r));
    l.f
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::interp::interp;

    /// `s = 0; i = 0; while i < n { s = s + i; i = i + 1 }; return s`, shared by the other modules' tests.
    pub(crate) fn sum_to() -> Prog {
        let (n, s, i) = (0, 1, 2);
        Prog {
            nparams: 1,
            nvars: 3,
            body: vec![
                Stmt::Assign(s, c(0)),
                Stmt::Assign(i, c(0)),
                Stmt::While(
                    bin(BinOp::Lt, v(i), v(n)),
                    vec![
                        Stmt::Assign(s, bin(BinOp::Add, v(s), v(i))),
                        Stmt::Assign(i, bin(BinOp::Add, v(i), c(1))),
                    ],
                ),
            ],
            ret: v(s),
        }
    }

    #[test]
    fn the_reference_evaluator_runs_a_loop() {
        assert_eq!(eval_prog(&sum_to(), &[5]), 10);
        assert_eq!(eval_prog(&sum_to(), &[-3]), 0, "the loop body never runs");
    }

    #[test]
    fn the_lowered_cfg_computes_what_the_source_does() {
        let f = lower_prog(&sum_to());
        assert!(
            f.blocks.len() >= 3,
            "entry, loop header, loop body and exit"
        );
        for n in -1..8 {
            assert_eq!(interp(&f, &[n]), eval_prog(&sum_to(), &[n]));
        }
    }
}
