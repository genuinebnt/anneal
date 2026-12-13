//! The seeded generator, the random programs of the soundness check and their concrete runs. Every loop is a
//! counted loop whose body never assigns the counter, but a body may assign the bound, so a run can diverge: fuel stops
//! it.

use crate::concrete::Conc;
use crate::lang::{B, Cmp, Cond, Expr, NV, Op, Prog, Stmt, cond, num, var};

/// A seeded xorshift generator, so every run sees the same sets and the same programs.
pub struct Rng(u64);
impl Rng {
    /// A generator that starts from `seed` (any value but 0).
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub(crate) fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
    pub(crate) fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

struct Gen<'a> {
    rng: &'a mut Rng,
    b: B,
    locked: Vec<usize>,
}
impl Gen<'_> {
    fn expr(&mut self, d: u32) -> Expr {
        let k = if d == 0 {
            self.rng.below(2)
        } else {
            self.rng.below(5)
        };
        match k {
            0 => num(self.rng.range(-3, 12)),
            1 => var(self.rng.below(NV as u64) as usize),
            _ => {
                let op = match self.rng.below(20) {
                    0..=6 => Op::Add,
                    7..=11 => Op::Sub,
                    12..=16 => Op::Mul,
                    _ => Op::Div,
                };
                let (l, r) = (self.expr(d - 1), self.expr(d - 1));
                self.b.bin(op, l, r)
            }
        }
    }
    fn free_var(&mut self) -> usize {
        loop {
            let v = self.rng.below(NV as u64) as usize;
            if !self.locked.contains(&v) {
                return v;
            }
        }
    }
    fn cond(&mut self) -> Cond {
        let op = [Cmp::Lt, Cmp::Le, Cmp::Gt, Cmp::Ge, Cmp::Eq, Cmp::Ne][self.rng.below(6) as usize];
        cond(op, self.expr(1), self.expr(1))
    }
    fn block(&mut self, depth: u32) -> Vec<Stmt> {
        let n = 1 + self.rng.below(3);
        let mut out = vec![];
        for _ in 0..n {
            self.stmt(depth, &mut out);
        }
        out
    }
    fn stmt(&mut self, depth: u32, out: &mut Vec<Stmt>) {
        match self.rng.below(100) {
            0..=39 => {
                let (v, e) = (self.free_var(), self.expr(2));
                out.push(self.b.assign(v, e));
            }
            40..=49 => {
                let (v, e) = (self.free_var(), self.expr(1));
                out.push(self.b.load(v, e));
            }
            50..=59 => {
                let (i, v) = (self.expr(1), self.expr(1));
                out.push(self.b.store(i, v));
            }
            60..=74 if depth > 0 => {
                let c = self.cond();
                let (t, e) = (self.block(depth - 1), self.block(depth - 1));
                out.push(Stmt::If(c, t, e));
            }
            75..=99 if depth > 0 => {
                // a counted loop: the body cannot assign the counter. It CAN assign a variable bound (and so diverge); the concrete runs have fuel.
                let c = self.free_var();
                self.locked.push(c);
                let bound = if self.rng.chance(60) {
                    num(self.rng.range(2, 20))
                } else {
                    var(self.rng.below(2) as usize)
                };
                out.push(self.b.assign(c, num(0)));
                let mut body = self.block(depth - 1);
                let inc = self.b.bin(Op::Add, var(c), num(1));
                body.push(self.b.assign(c, inc));
                out.push(Stmt::While(cond(Cmp::Lt, var(c), bound), body));
                self.locked.pop();
            }
            _ => {
                let (v, e) = (self.free_var(), self.expr(1));
                out.push(self.b.assign(v, e));
            }
        }
    }
}
pub(crate) fn random_prog(rng: &mut Rng) -> Prog {
    let r = |rng: &mut Rng| {
        let lo = rng.range(-10, 10);
        (lo, lo + rng.range(0, 12))
    };
    let ranges = [r(rng), r(rng)];
    let mut g = Gen {
        rng,
        b: B::default(),
        locked: vec![],
    };
    let stmts = g.block(2).into_iter().chain(g.block(2)).collect();
    Prog::new(stmts, ranges)
}

const FUEL: usize = 4000;
pub(crate) fn run_concrete(p: &Prog, rng: &mut Rng) -> Conc {
    let pick = |rng: &mut Rng, (lo, hi): (i64, i64)| match rng.below(6) {
        0 => lo,
        1 => hi,
        _ => rng.range(lo, hi),
    };
    let vars = [pick(rng, p.ranges[0]), pick(rng, p.ranges[1]), 0, 0];
    let mut c = Conc::new(vars, FUEL);
    c.exec(&p.stmts);
    assert!(c.fuel <= FUEL, "fuel only ever decreases");
    c
}
