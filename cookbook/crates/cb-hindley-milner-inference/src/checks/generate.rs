//! The seeded generator and type-directed term generation: `TermGen::build` makes a term OF a requested type (never
//! guess-and-filter), from literals, lambdas, pairs, lists, arithmetic, `if`, `let` and redexes.

use crate::syntax::{Expr, K, mk};
use crate::types::{Ty, fun, list, pair};

/// The xorshift generator every random term is drawn from.
pub struct Rng(u64);

impl Rng {
    /// A generator that starts from `seed` (any value but 0).
    pub fn new(seed: u64) -> Self {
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
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
}

pub(crate) struct TermGen<'a> {
    rng: &'a mut Rng,
    env: Vec<(String, Ty)>,
    fresh: usize,
}

pub(crate) fn op(name: &str, l: Expr, r: Expr) -> Expr {
    let f = mk(K::App(Box::new(mk(K::Var(name.into()))), Box::new(l)));
    mk(K::App(Box::new(f), Box::new(r)))
}
fn call(name: &str, a: Expr) -> Expr {
    mk(K::App(Box::new(mk(K::Var(name.into()))), Box::new(a)))
}

impl<'a> TermGen<'a> {
    /// A generator with an empty environment, drawing from `rng`.
    pub(crate) fn new(rng: &'a mut Rng) -> Self {
        TermGen {
            rng,
            env: vec![],
            fresh: 0,
        }
    }
    pub(crate) fn ground_type(&mut self, depth: usize) -> Ty {
        match if depth == 0 {
            self.rng.below(2)
        } else {
            self.rng.below(6)
        } {
            0 => Ty::Int,
            1 => Ty::Bool,
            2 => pair(self.ground_type(depth - 1), self.ground_type(depth - 1)),
            3 => list(self.ground_type(depth - 1)),
            _ => fun(self.ground_type(depth - 1), self.ground_type(depth - 1)),
        }
    }
    /// Direct uses of the environment: a variable of exactly type `t`, or a projection out of a pair variable.
    fn env_uses(&mut self, t: &Ty) -> Vec<Expr> {
        let mut out = vec![];
        for (x, xt) in &self.env {
            if xt == t {
                out.push(mk(K::Var(x.clone())));
            }
            if let Ty::Pair(a, b) = xt {
                if **a == *t {
                    out.push(call("fst", mk(K::Var(x.clone()))));
                }
                if **b == *t {
                    out.push(call("snd", mk(K::Var(x.clone()))));
                }
            }
        }
        out
    }
    pub(crate) fn build(&mut self, t: &Ty, d: usize) -> Option<Expr> {
        let mut opts: Vec<u8> = if d == 0 {
            vec![0, 1]
        } else {
            vec![0, 1, 2, 3, 4, 5, 5]
        };
        for i in (1..opts.len()).rev() {
            opts.swap(i, self.rng.below(i + 1));
        }
        opts.into_iter().find_map(|o| self.option(o, t, d))
    }
    fn option(&mut self, o: u8, t: &Ty, d: usize) -> Option<Expr> {
        let d1 = d.saturating_sub(1);
        match (o, t) {
            (0, _) => {
                let c = self.env_uses(t);
                if c.is_empty() {
                    None
                } else {
                    Some(c[self.rng.below(c.len())].clone())
                }
            }
            (1, Ty::Int) => Some(mk(K::Int(self.rng.below(10) as i64))),
            (1, Ty::Bool) => Some(mk(K::Bool(self.rng.chance(50)))),
            (1, Ty::Fun(a, b)) => {
                self.fresh += 1;
                let x = format!("x{}", self.fresh);
                self.env.push((x.clone(), (**a).clone()));
                let body = self.build(b, d1);
                self.env.pop();
                Some(mk(K::Lam(x, Box::new(body?))))
            }
            (1, Ty::Pair(a, b)) => Some(mk(K::Pair(
                Box::new(self.build(a, d1)?),
                Box::new(self.build(b, d1)?),
            ))),
            (1, Ty::List(a)) => {
                if d > 0 && self.rng.chance(60) {
                    Some(op("::", self.build(a, d1)?, self.build(t, d1)?))
                } else {
                    Some(mk(K::Nil))
                }
            }
            (2, Ty::Int) => Some(op(
                ["+", "-", "*"][self.rng.below(3)],
                self.build(&Ty::Int, d1)?,
                self.build(&Ty::Int, d1)?,
            )),
            (2, Ty::Bool) => Some(op(
                ["<", "=="][self.rng.below(2)],
                self.build(&Ty::Int, d1)?,
                self.build(&Ty::Int, d1)?,
            )),
            (3, _) => {
                let c = self.build(&Ty::Bool, d1)?;
                Some(mk(K::If(
                    Box::new(c),
                    Box::new(self.build(t, d1)?),
                    Box::new(self.build(t, d1)?),
                )))
            }
            (4, _) => {
                let u = self.ground_type(1);
                self.fresh += 1;
                let y = format!("y{}", self.fresh);
                let rhs = self.build(&u, d1)?;
                self.env.push((y.clone(), u));
                let body = self.build(t, d1);
                self.env.pop();
                Some(mk(K::Let(y, Box::new(rhs), Box::new(body?))))
            }
            (5, _) => {
                // A redex: pick an argument type (often one already in scope), build `f arg` with f : q -> t.
                let mut in_scope: Vec<Ty> = vec![];
                for (_, xt) in &self.env {
                    in_scope.push(xt.clone());
                    if let Ty::Pair(x, y) = xt {
                        in_scope.extend([(**x).clone(), (**y).clone()]);
                    }
                }
                let q = if !in_scope.is_empty() && self.rng.chance(60) {
                    in_scope[self.rng.below(in_scope.len())].clone()
                } else {
                    self.ground_type(1)
                };
                let f = self.build(&fun(q.clone(), t.clone()), d1)?;
                Some(mk(K::App(Box::new(f), Box::new(self.build(&q, d1)?))))
            }
            _ => None,
        }
    }
}

pub(crate) fn ground(t: &Ty) -> Ty {
    match t {
        Ty::Rigid(_) => Ty::Int,
        Ty::Fun(a, b) => fun(ground(a), ground(b)),
        Ty::Pair(a, b) => pair(ground(a), ground(b)),
        Ty::List(a) => list(ground(a)),
        other => other.clone(),
    }
}
