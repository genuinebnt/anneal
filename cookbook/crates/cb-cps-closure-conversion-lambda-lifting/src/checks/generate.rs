//! The seeded generator and random TYPED programs (ints and functions), built to be closed and to terminate.

use std::rc::Rc;

use crate::lang::{E, Name, Op, app, if_, kids, lam, let_, name, prim, size, var};
use crate::names::free_vars;

/// A seeded xorshift generator.
pub struct Rng(u64);
impl Rng {
    /// A generator that starts from `seed` (any value but 0).
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[derive(Clone, PartialEq)]
enum Ty {
    Int,
    Fun(Vec<Ty>, Box<Ty>),
}
const POOL: [&str; 6] = ["x", "y", "z", "f", "g", "k"];
struct Gen<'r> {
    rng: &'r mut Rng,
}
impl Gen<'_> {
    fn ty(&mut self, d: usize) -> Ty {
        if d == 0 || self.rng.below(3) > 0 {
            return Ty::Int;
        }
        let n = 1 + self.rng.below(2);
        Ty::Fun(
            (0..n).map(|_| self.ty(d - 1)).collect(),
            Box::new(self.ty(d - 1)),
        )
    }
    /// A random name from a tiny pool, so that shadowing is common.
    fn pick_name(&mut self, taken: &[Name]) -> Name {
        loop {
            let n = name(POOL[self.rng.below(POOL.len())]);
            if !taken.contains(&n) {
                return n;
            }
        }
    }
    fn params(&mut self, tys: &[Ty], ctx: &mut Vec<(Name, Ty)>) -> Vec<Name> {
        let mut ps: Vec<Name> = vec![];
        for t in tys {
            let p = self.pick_name(&ps);
            ctx.push((p.clone(), t.clone()));
            ps.push(p);
        }
        ps
    }
    fn variable(&mut self, ty: &Ty, ctx: &[(Name, Ty)]) -> Option<E> {
        // only the innermost binding of each name is visible
        let visible: Vec<&Name> = ctx
            .iter()
            .enumerate()
            .filter(|(i, (n, t))| t == ty && !ctx[i + 1..].iter().any(|(m, _)| m == n))
            .map(|(_, p)| &p.0)
            .collect();
        (!visible.is_empty()).then(|| var(visible[self.rng.below(visible.len())]))
    }
    fn term(&mut self, ty: &Ty, ctx: &mut Vec<(Name, Ty)>, d: usize) -> E {
        let roll = self.rng.below(if d == 0 { 3 } else { 12 });
        let mark = ctx.len();
        let e = match roll {
            0..=1 => match self.variable(ty, ctx) {
                Some(v) => v,
                None => self.canonical(ty, ctx, d),
            },
            2 => self.canonical(ty, ctx, d),
            3 | 4 if *ty == Ty::Int => {
                let op = [Op::Add, Op::Sub, Op::Mul, Op::Lt][self.rng.below(4)];
                prim(op, self.term(ty, ctx, d - 1), self.term(ty, ctx, d - 1))
            }
            5 => if_(
                self.term(&Ty::Int, ctx, d - 1),
                self.term(ty, ctx, d - 1),
                self.term(ty, ctx, d - 1),
            ),
            6 | 7 => {
                let t = self.ty(2);
                let def = self.term(&t, ctx, d - 1);
                let x = self.pick_name(&[]);
                ctx.push((x.clone(), t));
                let_(x, def, self.term(ty, ctx, d - 1))
            }
            8 | 9 => {
                let n = 1 + self.rng.below(2);
                let tys: Vec<Ty> = (0..n).map(|_| self.ty(1)).collect();
                let f = self.term(&Ty::Fun(tys.clone(), Box::new(ty.clone())), ctx, d - 1);
                app(f, tys.iter().map(|t| self.term(t, ctx, d - 1)).collect())
            }
            10 => self.recursion(ty, ctx, d),
            _ => self.canonical(ty, ctx, d),
        };
        ctx.truncate(mark);
        e
    }
    fn canonical(&mut self, ty: &Ty, ctx: &mut Vec<(Name, Ty)>, d: usize) -> E {
        match ty {
            Ty::Int => E::Int(self.rng.below(10) as i64),
            Ty::Fun(a, r) => {
                let mark = ctx.len();
                let ps = self.params(a, ctx);
                let body = self.term(r, ctx, d.saturating_sub(1));
                ctx.truncate(mark);
                lam(ps, body)
            }
        }
    }
    /// A recursive function that terminates for EVERY argument: it recurses only when 1 <= n <= 5, on n - 1.
    fn recursion(&mut self, ty: &Ty, ctx: &mut Vec<(Name, Ty)>, d: usize) -> E {
        let mark = ctx.len();
        let (f, n, r) = (self.pick_name(&[]), name("n"), name("r"));
        ctx.push((n.clone(), Ty::Int));
        let base = self.term(&Ty::Int, ctx, d - 1);
        // `n` and `r` are not in the name pool, so the guard and the recursive call cannot be shadowed
        let recur = app(var(&f), vec![prim(Op::Sub, var(&n), E::Int(1))]);
        ctx.push((r.clone(), Ty::Int));
        let step = self.term(&Ty::Int, ctx, d - 1);
        ctx.truncate(mark);
        let inner = let_(r, recur, step);
        let body = if_(
            prim(Op::Lt, var(&n), E::Int(1)),
            base.clone(),
            if_(prim(Op::Lt, E::Int(5), var(&n)), base, inner),
        );
        ctx.push((f.clone(), Ty::Fun(vec![Ty::Int], Box::new(Ty::Int))));
        let rest = self.term(ty, ctx, d - 1);
        E::LetRec(f, vec![n], Rc::new(body), Box::new(rest))
    }
}
/// `base` may not mention `f`: it is generated before `f` is in scope. But an OUTER `f` of the pool could be referenced by it,
/// and inside the body that name now means the new function. So reject bodies where that changed the type or meaning.
fn body_is_safe(e: &E) -> bool {
    match e {
        E::LetRec(f, _, body, rest) => {
            let E::If(_, base, other) = &**body else {
                return true;
            };
            let E::If(_, _, inner) = &**other else {
                return true;
            };
            let E::Let(_, _, step) = &**inner else {
                return true;
            };
            !free_vars(base).contains(f)
                && !free_vars(step).contains(f)
                && body_is_safe(base)
                && body_is_safe(step)
                && body_is_safe(rest)
        }
        other => kids(other).iter().all(|k| body_is_safe(k)),
    }
}
pub(crate) fn random_program(rng: &mut Rng) -> E {
    loop {
        let mut g = Gen { rng: &mut *rng };
        let e = g.term(&Ty::Int, &mut vec![], 5);
        if body_is_safe(&e) && size(&e) >= 8 {
            return e;
        }
    }
}
