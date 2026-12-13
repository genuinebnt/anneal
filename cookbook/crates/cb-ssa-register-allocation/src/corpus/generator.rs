//! Random structured programs for the whole-pipeline differential test. They nest `if` and `while`, and each loop counts
//! with a private counter nobody else assigns, so every program terminates.

use crate::corpus::Rng;
use crate::ir::BinOp;
use crate::source::{Expr, Prog, Stmt, bin, c, v};

struct Gen<'a> {
    rng: &'a mut Rng,
    nreg: usize,
    ncounters: usize,
}
impl Gen<'_> {
    fn expr(&mut self, depth: u32) -> Expr {
        if depth == 0 || self.rng.chance(25) {
            return if self.rng.chance(60) {
                v(self.rng.below(self.nreg as u64) as usize)
            } else {
                c(self.rng.range(-3, 8))
            };
        }
        let op = [
            BinOp::Add,
            BinOp::Add,
            BinOp::Sub,
            BinOp::Mul,
            BinOp::Lt,
            BinOp::Le,
            BinOp::Eq,
            BinOp::Ne,
        ][self.rng.below(8) as usize];
        bin(op, self.expr(depth - 1), self.expr(depth - 1))
    }
    fn stmts(&mut self, n: u64, depth: u32) -> Vec<Stmt> {
        let mut out = vec![];
        for _ in 0..n {
            let roll = self.rng.below(100);
            if roll < 60 || depth >= 2 {
                out.push(Stmt::Assign(
                    self.rng.below(self.nreg as u64) as usize,
                    self.expr(3),
                ));
            } else if roll < 82 {
                let cond = if self.rng.chance(10) {
                    c(self.rng.range(0, 1))
                } else {
                    self.expr(2)
                };
                let (a, b) = (self.rng.range(1, 3) as u64, self.rng.range(0, 2) as u64);
                out.push(Stmt::If(
                    cond,
                    self.stmts(a, depth + 1),
                    self.stmts(b, depth + 1),
                ));
            } else {
                // Bounded loop with a private counter nobody else assigns, so every program terminates.
                let ctr = self.nreg + self.ncounters;
                self.ncounters += 1;
                let (bound, n_body) = (self.rng.range(1, 4), self.rng.range(1, 3) as u64);
                let mut body = self.stmts(n_body, depth + 1);
                body.push(Stmt::Assign(ctr, bin(BinOp::Add, v(ctr), c(1))));
                out.push(Stmt::Assign(ctr, c(0)));
                out.push(Stmt::While(bin(BinOp::Lt, v(ctr), c(bound)), body));
            }
        }
        out
    }
}

pub(crate) fn gen_prog(rng: &mut Rng) -> Prog {
    let nparams = 2;
    let nreg = rng.range(4, 8) as usize;
    let mut g = Gen {
        rng,
        nreg,
        ncounters: 0,
    };
    let mut body: Vec<Stmt> = (nparams..nreg).map(|i| Stmt::Assign(i, c(0))).collect();
    for (i, s) in body.iter_mut().enumerate() {
        if let Stmt::Assign(_, e) = s {
            *e = c(i as i64 + 1);
        }
    }
    let n = g.rng.range(3, 7) as u64;
    body.extend(g.stmts(n, 0));
    // Observe every variable so none is trivially dead and register pressure stays high.
    let mut ret = v(0);
    for i in 1..nreg {
        ret = bin(BinOp::Add, ret, bin(BinOp::Mul, v(i), c(i as i64 + 1)));
    }
    Prog {
        nparams,
        nvars: nreg + g.ncounters,
        body,
        ret,
    }
}
