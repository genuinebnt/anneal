//! The seeded generator and random System T terms: well typed by construction, open (with neutrals), and optionally
//! rewritten into different but convertible terms.

use std::rc::Rc;

use crate::checks::naive::shift;
use crate::core::{Tm, app_tm, apps, lam_tm, nat_lit, prim};

/// The xorshift generator every random term is drawn from.
pub struct Rng(u64);

impl Rng {
    /// A generator that starts from `seed` (any value but 0).
    pub fn new(seed: u64) -> Self {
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

#[derive(Clone, Debug)]
pub(crate) enum Sty {
    N,
    F(Box<Sty>, Box<Sty>),
}
fn sty_tm(t: &Sty) -> Tm {
    match t {
        Sty::N => prim("Nat"),
        Sty::F(a, b) => Tm::Pi("_".into(), Box::new(sty_tm(a)), Rc::new(sty_tm(b))),
    }
}
fn same(a: &Sty, b: &Sty) -> bool {
    match (a, b) {
        (Sty::N, Sty::N) => true,
        (Sty::F(a1, a2), Sty::F(b1, b2)) => same(a1, b1) && same(a2, b2),
        _ => false,
    }
}
pub(crate) fn nat_fn() -> Sty {
    Sty::F(Box::new(Sty::N), Box::new(Sty::N))
}
fn gen_sty(r: &mut Rng, d: usize) -> Sty {
    if d == 0 || r.below(3) > 0 {
        Sty::N
    } else {
        Sty::F(Box::new(gen_sty(r, d - 1)), Box::new(gen_sty(r, d - 1)))
    }
}

/// A random well-typed System T term of type `ty` in context `ctx` (oldest first); with optional convertible-but-different rewrites.
pub(crate) fn gen_tm(r: &mut Rng, ty: &Sty, ctx: &[Sty], d: usize, mutate: bool) -> Tm {
    let vars: Vec<usize> = (0..ctx.len()).filter(|&p| same(&ctx[p], ty)).collect();
    let var_tm = |p: usize| Tm::V(ctx.len() - 1 - p);
    let mut t = if d == 0 {
        if !vars.is_empty() && r.below(2) == 0 {
            var_tm(vars[r.below(vars.len())])
        } else {
            match ty {
                Sty::N => nat_lit(r.below(3)),
                Sty::F(a, b) => {
                    let mut c2 = ctx.to_vec();
                    c2.push((**a).clone());
                    lam_tm("x", gen_tm(r, b, &c2, 0, mutate))
                }
            }
        }
    } else {
        match r.below(7) {
            0 if !vars.is_empty() => var_tm(vars[r.below(vars.len())]),
            1 if matches!(ty, Sty::N) => app_tm(prim("suc"), gen_tm(r, ty, ctx, d - 1, mutate)),
            2 => {
                // application of a function-typed term
                let a = gen_sty(r, 1);
                let f = Sty::F(Box::new(a.clone()), Box::new(ty.clone()));
                app_tm(
                    gen_tm(r, &f, ctx, d - 1, mutate),
                    gen_tm(r, &a, ctx, d - 1, mutate),
                )
            }
            3 | 4 => {
                // natrec at type `ty`: motive is constant, step gets the predecessor and the recursive result
                let mut c2 = ctx.to_vec();
                c2.push(Sty::N);
                c2.push(ty.clone());
                let step = lam_tm("k", lam_tm("r", gen_tm(r, ty, &c2, d - 1, mutate)));
                apps(
                    prim("natrec"),
                    vec![
                        lam_tm("_", sty_tm(ty)),
                        gen_tm(r, ty, ctx, d - 1, mutate),
                        step,
                        gen_tm(r, &Sty::N, ctx, d - 1, mutate),
                    ],
                )
            }
            _ => match ty {
                Sty::N => nat_lit(r.below(4)),
                Sty::F(a, b) => {
                    let mut c2 = ctx.to_vec();
                    c2.push((**a).clone());
                    lam_tm("x", gen_tm(r, b, &c2, d - 1, mutate))
                }
            },
        }
    };
    if mutate {
        t = match r.below(6) {
            // beta-expansion, let-expansion, natrec on zero, identity application: all CONVERTIBLE with `t`
            0 => app_tm(lam_tm("w", shift(&t, 0, 1)), nat_lit(r.below(2))),
            1 => Tm::Let("l".into(), Box::new(nat_lit(1)), Rc::new(shift(&t, 0, 1))),
            2 => apps(
                prim("natrec"),
                vec![
                    lam_tm("_", prim("Nat")),
                    t,
                    lam_tm("k", lam_tm("r", Tm::V(0))),
                    nat_lit(0),
                ],
            ),
            3 => app_tm(lam_tm("i", Tm::V(0)), t),
            4 if matches!(ty, Sty::F(..)) => lam_tm("e", app_tm(shift(&t, 0, 1), Tm::V(0))), // eta-expansion
            _ => t,
        };
    }
    t
}

/// Rewrite `t` into a different but convertible term (same mutation family as in `gen_tm`).
pub(crate) fn gen_tm_from(r: &mut Rng, t: &Tm, ty: &Sty) -> Tm {
    match r.below(5) {
        0 => app_tm(lam_tm("w", shift(t, 0, 1)), nat_lit(r.below(3))),
        1 => Tm::Let("l".into(), Box::new(nat_lit(2)), Rc::new(shift(t, 0, 1))),
        2 => apps(
            prim("natrec"),
            vec![
                lam_tm("_", prim("Nat")),
                t.clone(),
                lam_tm("k", lam_tm("r", Tm::V(0))),
                nat_lit(0),
            ],
        ),
        3 if matches!(ty, Sty::F(..)) => lam_tm("e", app_tm(shift(t, 0, 1), Tm::V(0))),
        _ => app_tm(lam_tm("i", Tm::V(0)), t.clone()),
    }
}
