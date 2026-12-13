//! The front end: a small structured language (`for`, `do-while`, `if`, loads and stores with optional checks)
//! lowered to the CFG IR. Every array access gets a `Check`; a MASKED index is first ANDed with 15, so it is always in
//! range and the check never fires.

use crate::ir::{ALEN, BOp, Block, Func, Ins, Reg, Term};

#[derive(Clone, Debug)]
pub(crate) enum E {
    C(i64),
    V(usize),
    Bin(BOp, Box<E>, Box<E>),
    Ld(usize, Box<E>, bool),
}
#[derive(Clone, Debug)]
pub(crate) enum S {
    Assign(usize, E),
    Store(usize, E, bool, E),
    For {
        iv: usize,
        lo: i64,
        hi: E,
        step: i64,
        body: Vec<S>,
    },
    DoWhile {
        iv: usize,
        n: E,
        body: Vec<S>,
    },
    If(E, Vec<S>, Vec<S>),
}
const NVARS: usize = 10; // v0 = n, v1 = m (inputs), v2..v7 data, v8/v9 loop counters

struct Lower {
    f: Func,
    cur: usize,
}
impl Lower {
    fn block(&mut self) -> usize {
        self.f.blocks.push(Block {
            ins: vec![],
            term: Term::Ret(0),
        });
        self.f.blocks.len() - 1
    }
    fn emit(&mut self, i: Ins) {
        self.f.blocks[self.cur].ins.push(i);
    }
    fn end(&mut self, t: Term) {
        self.f.blocks[self.cur].term = t;
    }
    fn konst(&mut self, c: i64) -> Reg {
        let r = self.f.fresh();
        self.emit(Ins::Const(r, c));
        r
    }
    fn idx(&mut self, e: &E, masked: bool, arr: usize) -> Reg {
        let mut r = self.expr(e);
        if masked {
            let m = self.konst(ALEN - 1);
            let d = self.f.fresh();
            self.emit(Ins::Bin(d, BOp::And, r, m));
            r = d;
        }
        self.emit(Ins::Check(r, arr));
        r
    }
    fn expr(&mut self, e: &E) -> Reg {
        match e {
            E::C(c) => self.konst(*c),
            E::V(v) => *v,
            E::Bin(op, a, b) => {
                let (x, y) = (self.expr(a), self.expr(b));
                let d = self.f.fresh();
                self.emit(Ins::Bin(d, *op, x, y));
                d
            }
            E::Ld(arr, ix, masked) => {
                let r = self.idx(ix, *masked, *arr);
                let d = self.f.fresh();
                self.emit(Ins::Load(d, *arr, r));
                d
            }
        }
    }
    fn stmts(&mut self, ss: &[S]) {
        for s in ss {
            self.stmt(s);
        }
    }
    fn stmt(&mut self, s: &S) {
        match s {
            S::Assign(v, e) => {
                let r = self.expr(e);
                self.emit(Ins::Mov(*v, r));
            }
            S::Store(arr, ix, masked, val) => {
                let r = self.idx(ix, *masked, *arr);
                let v = self.expr(val);
                self.emit(Ins::Store(*arr, r, v));
            }
            S::For {
                iv,
                lo,
                hi,
                step,
                body,
            } => {
                let hr = self.expr(hi);
                let th = self.f.fresh();
                self.emit(Ins::Mov(th, hr)); // the bound is evaluated once
                self.emit(Ins::Const(*iv, *lo));
                let (h, b, x) = (self.block(), self.block(), self.block());
                self.end(Term::Jmp(h));
                self.cur = h;
                let c = self.f.fresh();
                self.emit(Ins::Bin(c, BOp::Lt, *iv, th));
                self.end(Term::Br(c, b, x));
                self.cur = b;
                self.stmts(body);
                let st = self.konst(*step);
                self.emit(Ins::Bin(*iv, BOp::Add, *iv, st));
                self.end(Term::Jmp(h));
                self.cur = x;
            }
            S::DoWhile { iv, n, body } => {
                let nr = self.expr(n);
                let th = self.f.fresh();
                self.emit(Ins::Mov(th, nr));
                self.emit(Ins::Const(*iv, 0));
                let (b, x) = (self.block(), self.block());
                self.end(Term::Jmp(b));
                self.cur = b;
                self.stmts(body);
                let one = self.konst(1);
                self.emit(Ins::Bin(*iv, BOp::Add, *iv, one));
                let c = self.f.fresh();
                self.emit(Ins::Bin(c, BOp::Lt, *iv, th));
                self.end(Term::Br(c, b, x));
                self.cur = x;
            }
            S::If(c, t, e) => {
                let cr = self.expr(c);
                let (tb, eb, j) = (self.block(), self.block(), self.block());
                self.end(Term::Br(cr, tb, eb));
                self.cur = tb;
                self.stmts(t);
                self.end(Term::Jmp(j));
                self.cur = eb;
                self.stmts(e);
                self.end(Term::Jmp(j));
                self.cur = j;
            }
        }
    }
}
pub(crate) fn lower(body: &[S]) -> Func {
    let mut l = Lower {
        f: Func {
            blocks: vec![],
            nregs: NVARS,
        },
        cur: 0,
    };
    l.block();
    l.stmts(body);
    l.end(Term::Ret(2));
    l.f
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checks(f: &Func) -> usize {
        f.blocks
            .iter()
            .flat_map(|b| &b.ins)
            .filter(|i| matches!(i, Ins::Check(..)))
            .count()
    }

    #[test]
    fn every_access_gets_a_check_and_a_masked_index_is_anded_first() {
        let plain = lower(&[S::Store(0, E::V(2), false, E::C(1))]);
        let masked = lower(&[S::Store(0, E::V(2), true, E::C(1))]);
        assert_eq!((checks(&plain), checks(&masked)), (1, 1));
        let ands = |f: &Func| {
            let ins = f.blocks.iter().flat_map(|b| &b.ins);
            ins.filter(|i| matches!(i, Ins::Bin(_, BOp::And, ..)))
                .count()
        };
        assert_eq!((ands(&plain), ands(&masked)), (0, 1));
    }

    #[test]
    fn a_for_loop_lowers_to_a_header_a_body_and_an_exit() {
        let f = lower(&[S::For {
            iv: 8,
            lo: 0,
            hi: E::V(0),
            step: 1,
            body: vec![S::Assign(2, E::V(8))],
        }]);
        assert!(f.blocks.len() >= 3);
        assert!(f.blocks.iter().any(|b| matches!(b.term, Term::Br(..))));
    }
}
