//! Combinators: BRACKET ABSTRACTION removes variables altogether (S K I, optimised with B, C and eta), and a
//! reducer for the variable-free terms it produces.

use crate::named::{T, app, var};
use crate::parser::pt;

// ------------------------------------------------------------------ combinators (bracket abstraction)
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Cb {
    S,
    K,
    I,
    B,
    C,
    At(String),
    Ap(Box<Cb>, Box<Cb>),
}
pub(crate) fn ap(a: Cb, b: Cb) -> Cb {
    Cb::Ap(Box::new(a), Box::new(b))
}
pub(crate) fn show_cb(c: &Cb) -> String {
    match c {
        Cb::S => "S".into(),
        Cb::K => "K".into(),
        Cb::I => "I".into(),
        Cb::B => "B".into(),
        Cb::C => "C".into(),
        Cb::At(x) => x.clone(),
        Cb::Ap(f, a) => {
            let rhs = match &**a {
                Cb::Ap(..) => format!("({})", show_cb(a)),
                _ => show_cb(a),
            };
            format!("{} {rhs}", show_cb(f))
        }
    }
}
pub(crate) fn cb_size(c: &Cb) -> usize {
    match c {
        Cb::Ap(f, a) => 1 + cb_size(f) + cb_size(a),
        _ => 1,
    }
}
fn occurs(x: &str, c: &Cb) -> bool {
    match c {
        Cb::At(y) => y == x,
        Cb::Ap(f, a) => occurs(x, f) || occurs(x, a),
        _ => false,
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Opt {
    bc: bool,  // use B and C
    eta: bool, // use [x](E x) = E
}
pub(crate) const NAIVE: Opt = Opt {
    bc: false,
    eta: false,
};
pub(crate) const BC: Opt = Opt {
    bc: true,
    eta: false,
};
pub(crate) const BC_ETA: Opt = Opt {
    bc: true,
    eta: true,
};
/// `[x]c`: a combinator term `r` without `x` such that `r x` reduces to `c`.
fn abstract_var(x: &str, c: &Cb, o: Opt) -> Cb {
    if o.bc && !occurs(x, c) {
        return ap(Cb::K, c.clone());
    }
    match c {
        Cb::At(y) if y == x => Cb::I,
        Cb::Ap(e1, e2) => {
            if o.eta && **e2 == Cb::At(x.to_string()) && !occurs(x, e1) {
                return (**e1).clone();
            }
            if o.bc {
                if !occurs(x, e1) {
                    return ap(ap(Cb::B, (**e1).clone()), abstract_var(x, e2, o));
                }
                if !occurs(x, e2) {
                    return ap(ap(Cb::C, abstract_var(x, e1, o)), (**e2).clone());
                }
            }
            ap(ap(Cb::S, abstract_var(x, e1, o)), abstract_var(x, e2, o))
        }
        _ => ap(Cb::K, c.clone()), // naive: constants and other variables
    }
}
/// Translate inside-out so each lambda sees an already variable-free body (shadowing is then harmless).
pub(crate) fn to_comb(t: &T, o: Opt) -> Cb {
    match t {
        T::V(x) => Cb::At(x.clone()),
        T::A(f, a) => ap(to_comb(f, o), to_comb(a, o)),
        T::L(x, b) => abstract_var(x, &to_comb(b, o), o),
    }
}
pub(crate) fn from_comb(c: &Cb) -> T {
    match c {
        Cb::S => pt(r"\s1 s2 s3. s1 s3 (s2 s3)"),
        Cb::K => pt(r"\s1 s2. s1"),
        Cb::I => pt(r"\s1. s1"),
        Cb::B => pt(r"\s1 s2 s3. s1 (s2 s3)"),
        Cb::C => pt(r"\s1 s2 s3. s1 s3 s2"),
        Cb::At(x) => var(x),
        Cb::Ap(f, a) => app(from_comb(f), from_comb(a)),
    }
}
fn spine(c: &Cb) -> (&Cb, Vec<&Cb>) {
    let (mut h, mut args) = (c, vec![]);
    while let Cb::Ap(f, a) = h {
        args.push(&**a);
        h = f;
    }
    args.reverse();
    (h, args)
}
fn rebuild(h: Cb, args: &[Cb]) -> Cb {
    args.iter().fold(h, |acc, a| ap(acc, a.clone()))
}
/// One leftmost-outermost step, also reducing inside arguments (full normalisation of a lambda-free term).
fn step_cb(c: &Cb) -> Option<Cb> {
    let (h, args) = spine(c);
    let a: Vec<Cb> = args.iter().map(|x| (*x).clone()).collect();
    let r = match (h, a.len()) {
        (Cb::I, n) if n >= 1 => Some(rebuild(a[0].clone(), &a[1..])),
        (Cb::K, n) if n >= 2 => Some(rebuild(a[0].clone(), &a[2..])),
        (Cb::S, n) if n >= 3 => Some(rebuild(
            ap(
                ap(a[0].clone(), a[2].clone()),
                ap(a[1].clone(), a[2].clone()),
            ),
            &a[3..],
        )),
        (Cb::B, n) if n >= 3 => Some(rebuild(
            ap(a[0].clone(), ap(a[1].clone(), a[2].clone())),
            &a[3..],
        )),
        (Cb::C, n) if n >= 3 => Some(rebuild(
            ap(ap(a[0].clone(), a[2].clone()), a[1].clone()),
            &a[3..],
        )),
        _ => None,
    };
    if r.is_some() {
        return r;
    }
    for (i, x) in a.iter().enumerate() {
        if let Some(x2) = step_cb(x) {
            let mut b = a.clone();
            b[i] = x2;
            return Some(rebuild(h.clone(), &b));
        }
    }
    None
}
pub(crate) fn nf_cb(c: &Cb, fuel: usize) -> Option<Cb> {
    let mut cur = c.clone();
    for _ in 0..fuel {
        match step_cb(&cur) {
            None => return Some(cur),
            Some(n) => {
                if cb_size(&n) > 50_000 {
                    return None;
                }
                cur = n;
            }
        }
    }
    None
}
/// Count the f's in `f (f (... x))`.
pub(crate) fn decode_f_x(c: &Cb) -> Option<usize> {
    match c {
        Cb::At(x) if x == "x" => Some(0),
        Cb::Ap(f, a) if **f == Cb::At("f".into()) => decode_f_x(a).map(|n| n + 1),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eta_removes_a_trailing_variable() {
        assert_eq!(show_cb(&to_comb(&pt(r"\x. f x"), BC_ETA)), "f");
        assert_eq!(show_cb(&to_comb(&pt(r"\x. f x"), BC)), "B f I");
    }

    #[test]
    fn k_and_s_reduce_by_their_rules() {
        let (a, b, c) = (Cb::At("a".into()), Cb::At("b".into()), Cb::At("c".into()));
        assert_eq!(
            nf_cb(&ap(ap(Cb::K, a.clone()), b.clone()), 10),
            Some(a.clone())
        );
        let s = ap(ap(ap(Cb::S, a.clone()), b.clone()), c.clone());
        assert_eq!(nf_cb(&s, 10), Some(ap(ap(a, c.clone()), ap(b, c))));
    }
}
