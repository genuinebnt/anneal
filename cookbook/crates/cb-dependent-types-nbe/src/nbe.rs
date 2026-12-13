//! Normalisation by evaluation. Values use de Bruijn LEVELS: closures for lambdas, neutrals for stuck terms.
//! `eval` turns a term into a value, `app` and `reduce_elim` hold every computation rule, and `quote` reads a value
//! back into a term. The metavariable store lives here too, so `force` can look through solved holes.

use std::cell::RefCell;
use std::rc::Rc;

use crate::core::{Tm, apps, prim_info};

#[derive(Clone, Debug)]
pub(crate) enum Val {
    Lam(String, Rc<Clo>),
    Pi(String, Rc<Val>, Rc<Clo>),
    Ty,
    /// a constructor / type former / partially applied primitive
    Prim(&'static str, Vec<Val>),
    /// stuck term: a head applied to arguments
    Neu(Head, Vec<Val>),
}

#[derive(Clone, Debug)]
pub(crate) enum Head {
    Lvl(usize),
    Meta(usize),
    /// a saturated eliminator whose scrutinee is not a constructor yet
    Stuck(&'static str, Vec<Val>),
}

#[derive(Debug)]
pub(crate) struct Clo {
    env: Vec<Val>,
    body: Rc<Tm>,
}

impl Clo {
    pub(crate) fn apply(&self, v: Val) -> Val {
        let mut e = self.env.clone();
        e.push(v);
        eval(&e, &self.body)
    }
}
pub(crate) fn var(l: usize) -> Val {
    Val::Neu(Head::Lvl(l), vec![])
}

// metavariable store: thread-local so that eval/quote need not thread it through every call
pub(crate) struct MetaInfo {
    pub(crate) sol: Option<Val>,
    lvl: usize,
}
thread_local! {
    pub(crate) static METAS: RefCell<Vec<MetaInfo>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn new_meta(lvl: usize) -> usize {
    METAS.with(|m| {
        let mut m = m.borrow_mut();
        m.push(MetaInfo { sol: None, lvl });
        m.len() - 1
    })
}
pub(crate) fn meta_sol(m: usize) -> Option<Val> {
    METAS.with(|ms| ms.borrow()[m].sol.clone())
}
pub(crate) fn meta_lvl(m: usize) -> usize {
    METAS.with(|ms| ms.borrow()[m].lvl)
}

/// Resolve solved metas at the head of a value.
pub(crate) fn force(v: &Val) -> Val {
    let mut cur = v.clone();
    loop {
        match &cur {
            Val::Neu(Head::Meta(m), sp) => match meta_sol(*m) {
                Some(s) => cur = sp.iter().fold(s, |f, a| app(f, a.clone())),
                None => return cur,
            },
            _ => return cur,
        }
    }
}
pub(crate) fn app(f: Val, a: Val) -> Val {
    match force(&f) {
        Val::Lam(_, c) => c.apply(a),
        Val::Prim(p, mut args) => {
            args.push(a);
            let (arity, elim) = prim_info(p);
            if elim && args.len() == arity {
                reduce_elim(p, args)
            } else {
                Val::Prim(p, args)
            }
        }
        Val::Neu(h, mut sp) => {
            sp.push(a);
            Val::Neu(h, sp)
        }
        other => {
            panic!("applying a non-function (ill-typed term reached the evaluator): {other:?}")
        }
    }
}

/// The computation rules of the whole theory.
fn reduce_elim(p: &'static str, a: Vec<Val>) -> Val {
    let stuck = |a: Vec<Val>| Val::Neu(Head::Stuck(p, a), vec![]);
    match p {
        "natrec" => match force(&a[3]) {
            Val::Prim("zero", _) => a[1].clone(),
            Val::Prim("suc", m) => {
                let rec = reduce_elim(
                    "natrec",
                    vec![a[0].clone(), a[1].clone(), a[2].clone(), m[0].clone()],
                );
                app(app(a[2].clone(), m[0].clone()), rec)
            }
            _ => stuck(a),
        },
        "vecrec" => match force(&a[5]) {
            Val::Prim("nil", _) => a[2].clone(),
            Val::Prim("cons", c) => {
                let rec = reduce_elim(
                    "vecrec",
                    vec![
                        a[0].clone(),
                        a[1].clone(),
                        a[2].clone(),
                        a[3].clone(),
                        c[1].clone(),
                        c[3].clone(),
                    ],
                );
                [c[1].clone(), c[2].clone(), c[3].clone(), rec]
                    .into_iter()
                    .fold(a[3].clone(), app)
            }
            _ => stuck(a),
        },
        "J" => match force(&a[5]) {
            Val::Prim("refl", _) => a[3].clone(),
            _ => stuck(a),
        },
        _ => unreachable!(),
    }
}
pub(crate) fn eval(env: &[Val], t: &Tm) -> Val {
    match t {
        Tm::V(i) => env[env.len() - 1 - i].clone(),
        Tm::Lam(n, b) => Val::Lam(
            n.clone(),
            Rc::new(Clo {
                env: env.to_vec(),
                body: b.clone(),
            }),
        ),
        Tm::App(f, a) => app(eval(env, f), eval(env, a)),
        Tm::Pi(n, a, b) => Val::Pi(
            n.clone(),
            Rc::new(eval(env, a)),
            Rc::new(Clo {
                env: env.to_vec(),
                body: b.clone(),
            }),
        ),
        Tm::Ty => Val::Ty,
        Tm::Prim(p) => Val::Prim(p, vec![]),
        Tm::Meta(m) => Val::Neu(Head::Meta(*m), vec![]),
        Tm::Let(_, d, b) => {
            let mut e = env.to_vec();
            e.push(eval(env, d));
            eval(&e, b)
        }
    }
}

/// Read a value back into a term: levels become indices relative to the current depth `lvl`.
pub(crate) fn quote(lvl: usize, v: &Val) -> Tm {
    match force(v) {
        Val::Lam(n, c) => Tm::Lam(n, Rc::new(quote(lvl + 1, &c.apply(var(lvl))))),
        Val::Pi(n, a, c) => Tm::Pi(
            n,
            Box::new(quote(lvl, &a)),
            Rc::new(quote(lvl + 1, &c.apply(var(lvl)))),
        ),
        Val::Ty => Tm::Ty,
        Val::Prim(p, args) => apps(Tm::Prim(p), args.iter().map(|a| quote(lvl, a)).collect()),
        Val::Neu(h, sp) => {
            let head = match h {
                Head::Lvl(l) => Tm::V(lvl - l - 1),
                Head::Meta(m) => Tm::Meta(m),
                Head::Stuck(p, args) => {
                    apps(Tm::Prim(p), args.iter().map(|a| quote(lvl, a)).collect())
                }
            };
            apps(head, sp.iter().map(|a| quote(lvl, a)).collect())
        }
    }
}
pub(crate) fn nbe_nf(ctx_len: usize, t: &Tm) -> Tm {
    let env: Vec<Val> = (0..ctx_len).map(var).collect();
    quote(ctx_len, &eval(&env, t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{app_tm, lam_tm, nat_lit, prim};

    #[test]
    fn a_beta_redex_evaluates_away() {
        let t = app_tm(lam_tm("x", app_tm(prim("suc"), Tm::V(0))), nat_lit(2));
        assert_eq!(nbe_nf(0, &t), nat_lit(3));
    }

    #[test]
    fn natrec_computes_on_a_numeral_and_sticks_on_a_variable() {
        // natrec (\_. Nat) 0 (\k r. suc r) n: the identity on numerals
        let motive = lam_tm("_", prim("Nat"));
        let step = lam_tm("k", lam_tm("r", app_tm(prim("suc"), Tm::V(0))));
        let on = |n: Tm| {
            apps(
                prim("natrec"),
                vec![motive.clone(), nat_lit(0), step.clone(), n],
            )
        };
        assert_eq!(nbe_nf(0, &on(nat_lit(2))), nat_lit(2));
        // with a free variable the eliminator is a neutral and reads back unchanged
        assert_eq!(nbe_nf(1, &on(Tm::V(0))), on(Tm::V(0)));
    }

    #[test]
    fn quote_turns_levels_back_into_indices() {
        // under two binders, level 0 is the outer variable: index 1
        assert_eq!(quote(2, &var(0)), Tm::V(1));
        assert_eq!(quote(2, &var(1)), Tm::V(0));
    }
}
