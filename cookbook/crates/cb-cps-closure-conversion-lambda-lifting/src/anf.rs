//! Stage 1, A-NORMAL FORM: every argument of a call, operator and `if` is atomic, and every intermediate result has
//! a name. The translation takes its continuation as a Rust closure (`Cont`), the same trick the
//! one-pass CPS transform uses.

use std::rc::Rc;

use crate::lang::{E, app, if_, lam, let_, prim, var};
use crate::names::Fresh;

pub(crate) type Cont<'a> = Box<dyn FnOnce(E) -> E + 'a>;
fn is_atom(e: &E) -> bool {
    matches!(e, E::Int(_) | E::Var(_) | E::Lam(..))
}
pub(crate) fn anf(e: &E, fresh: &Fresh) -> E {
    normalise(e, fresh, Box::new(|x| x))
}
/// Normalise `e` and pass its result (atomic, or one operation on atoms) to `k`.
fn normalise<'a>(e: &'a E, fresh: &'a Fresh, k: Cont<'a>) -> E {
    match e {
        E::Int(_) | E::Var(_) => k(e.clone()),
        E::Lam(ps, b) => k(lam(ps.clone(), anf(b, fresh))),
        E::Prim(o, a, b) => atomise(
            a,
            fresh,
            Box::new(move |a| atomise(b, fresh, Box::new(move |b| k(prim(*o, a, b))))),
        ),
        E::If(c, t, f) => atomise(
            c,
            fresh,
            Box::new(move |c| k(if_(c, anf(t, fresh), anf(f, fresh)))),
        ),
        E::App(f, args) => atomise(
            f,
            fresh,
            Box::new(move |f| atomise_all(args, vec![], fresh, Box::new(move |a| k(app(f, a))))),
        ),
        E::Let(x, d, b) => normalise(
            d,
            fresh,
            Box::new(move |d| let_(x.clone(), d, normalise(b, fresh, k))),
        ),
        E::LetRec(f, ps, fb, rest) => E::LetRec(
            f.clone(),
            ps.clone(),
            Rc::new(anf(fb, fresh)),
            Box::new(normalise(rest, fresh, k)),
        ),
        E::Halt(a) => atomise(a, fresh, Box::new(move |a| k(E::Halt(Box::new(a))))),
    }
}
/// Like `normalise`, but name the result if it is not atomic.
fn atomise<'a>(e: &'a E, fresh: &'a Fresh, k: Cont<'a>) -> E {
    normalise(
        e,
        fresh,
        Box::new(move |r| {
            if is_atom(&r) {
                k(r)
            } else {
                let t = fresh.name("t");
                let_(t.clone(), r, k(var(&t)))
            }
        }),
    )
}
fn atomise_all<'a>(
    rest: &'a [E],
    mut done: Vec<E>,
    fresh: &'a Fresh,
    k: Box<dyn FnOnce(Vec<E>) -> E + 'a>,
) -> E {
    match rest.split_first() {
        None => k(done),
        Some((first, rest)) => atomise(
            first,
            fresh,
            Box::new(move |a| {
                done.push(a);
                atomise_all(rest, done, fresh, k)
            }),
        ),
    }
}
fn atom_ok(e: &E) -> bool {
    match e {
        E::Lam(_, b) => is_anf(b),
        other => is_atom(other),
    }
}
/// An atom, or one operation whose operands are atoms.
fn op_ok(e: &E) -> bool {
    match e {
        E::Prim(_, a, b) => atom_ok(a) && atom_ok(b),
        E::App(f, a) => atom_ok(f) && a.iter().all(atom_ok),
        E::If(c, t, f) => atom_ok(c) && is_anf(t) && is_anf(f),
        other => atom_ok(other),
    }
}
pub(crate) fn is_anf(e: &E) -> bool {
    match e {
        E::Let(_, d, b) => op_ok(d) && is_anf(b),
        E::LetRec(_, _, fb, rest) => is_anf(fb) && is_anf(rest),
        other => op_ok(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::{Meter, eval, int};
    use crate::parser::parse;

    #[test]
    fn every_argument_becomes_atomic_and_the_result_stays() {
        let p = parse("(+ (* 2 3) ((fn (x) (+ x 1)) (- 9 4)))");
        assert!(!is_anf(&p));
        let a = anf(&p, &Fresh::default());
        assert!(is_anf(&a), "{}", crate::lang::show(&a));
        assert_eq!(int(&eval(&a, &None, &mut Meter::default())), 12);
    }
}
