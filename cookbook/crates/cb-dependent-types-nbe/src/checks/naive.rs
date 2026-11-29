//! The oracle: a naive normaliser by repeated substitution, slow and simple. `eta_short` and `strip` let the checks
//! compare beta-eta normal forms without binder names.

use std::rc::Rc;

use crate::core::{Tm, app_tm, apps, spine, uses};

pub(crate) fn shift(t: &Tm, c: usize, k: usize) -> Tm {
    match t {
        Tm::V(i) => Tm::V(if *i >= c { i + k } else { *i }),
        Tm::Lam(n, b) => Tm::Lam(n.clone(), Rc::new(shift(b, c + 1, k))),
        Tm::App(f, a) => app_tm(shift(f, c, k), shift(a, c, k)),
        Tm::Pi(n, a, b) => Tm::Pi(
            n.clone(),
            Box::new(shift(a, c, k)),
            Rc::new(shift(b, c + 1, k)),
        ),
        Tm::Let(n, d, b) => Tm::Let(
            n.clone(),
            Box::new(shift(d, c, k)),
            Rc::new(shift(b, c + 1, k)),
        ),
        _ => t.clone(),
    }
}

/// Substitute `s` for index `j`, removing that binder (indices above `j` drop by one).
fn subst(t: &Tm, j: usize, s: &Tm) -> Tm {
    match t {
        Tm::V(i) => match (*i).cmp(&j) {
            std::cmp::Ordering::Equal => shift(s, 0, j),
            std::cmp::Ordering::Greater => Tm::V(i - 1),
            std::cmp::Ordering::Less => t.clone(),
        },
        Tm::Lam(n, b) => Tm::Lam(n.clone(), Rc::new(subst(b, j + 1, s))),
        Tm::App(f, a) => app_tm(subst(f, j, s), subst(a, j, s)),
        Tm::Pi(n, a, b) => Tm::Pi(
            n.clone(),
            Box::new(subst(a, j, s)),
            Rc::new(subst(b, j + 1, s)),
        ),
        Tm::Let(n, d, b) => Tm::Let(
            n.clone(),
            Box::new(subst(d, j, s)),
            Rc::new(subst(b, j + 1, s)),
        ),
        _ => t.clone(),
    }
}

/// Strong normalisation by repeated substitution. Quadratic and slow; used only as a differential oracle.
pub(crate) fn nf_naive(t: &Tm) -> Tm {
    match t {
        Tm::Lam(n, b) => Tm::Lam(n.clone(), Rc::new(nf_naive(b))),
        Tm::Pi(n, a, b) => Tm::Pi(n.clone(), Box::new(nf_naive(a)), Rc::new(nf_naive(b))),
        Tm::Let(_, d, b) => nf_naive(&subst(b, 0, d)),
        Tm::App(..) => {
            let (h, args) = spine(t);
            let h = nf_naive(h);
            if let Tm::Lam(_, b) = &h {
                let first = subst(b, 0, args[0]);
                return nf_naive(&args[1..].iter().fold(first, |f, a| app_tm(f, (*a).clone())));
            }
            let args: Vec<Tm> = args.iter().map(|a| nf_naive(a)).collect();
            if let Tm::Prim("natrec") = h
                && args.len() >= 4
            {
                let (n_head, n_args) = spine(&args[3]);
                let rest = |t: Tm| nf_naive(&args[4..].iter().fold(t, |f, a| app_tm(f, a.clone())));
                match (n_head, n_args.as_slice()) {
                    (Tm::Prim("zero"), []) => return rest(args[1].clone()),
                    (Tm::Prim("suc"), [m]) => {
                        let r = apps(
                            Tm::Prim("natrec"),
                            vec![
                                args[0].clone(),
                                args[1].clone(),
                                args[2].clone(),
                                (*m).clone(),
                            ],
                        );
                        return rest(app_tm(app_tm(args[2].clone(), (*m).clone()), r));
                    }
                    _ => {}
                }
            }
            apps(h, args)
        }
        _ => t.clone(),
    }
}

/// Eta-contract a beta-normal term: `\x. f x` becomes `f` when `f` does not mention `x`. Bottom-up, so nested redexes collapse too.
/// The checker's conversion includes eta, so an oracle for CONVERSION must compare beta-eta normal forms. `nf_naive` alone (like `nbe_nf`,
/// which does not eta-reduce either) tells `\x. f x` and `f` apart although they are definitionally equal.
pub(crate) fn eta_short(t: &Tm) -> Tm {
    match t {
        Tm::Lam(n, b) => {
            let b = eta_short(b);
            match &b {
                // index 0 is unused in `f`, so substituting anything for it only lowers the other indices by one
                Tm::App(f, a) if **a == Tm::V(0) && !uses(f, 0) => subst(f, 0, &Tm::Ty),
                _ => Tm::Lam(n.clone(), Rc::new(b)),
            }
        }
        Tm::App(f, a) => app_tm(eta_short(f), eta_short(a)),
        Tm::Pi(n, a, b) => Tm::Pi(n.clone(), Box::new(eta_short(a)), Rc::new(eta_short(b))),
        Tm::Let(n, d, b) => Tm::Let(n.clone(), Box::new(eta_short(d)), Rc::new(eta_short(b))),
        _ => t.clone(),
    }
}

/// Binder names are cosmetic; compare terms without them.
pub(crate) fn strip(t: &Tm) -> Tm {
    match t {
        Tm::Lam(_, b) => Tm::Lam("_".into(), Rc::new(strip(b))),
        Tm::Pi(_, a, b) => Tm::Pi("_".into(), Box::new(strip(a)), Rc::new(strip(b))),
        Tm::App(f, a) => app_tm(strip(f), strip(a)),
        Tm::Let(_, d, b) => Tm::Let("_".into(), Box::new(strip(d)), Rc::new(strip(b))),
        _ => t.clone(),
    }
}
