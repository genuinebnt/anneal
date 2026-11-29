//! Named terms: a variable, `\x. body` or an application. Printing, free variables, CAPTURE-AVOIDING substitution
//! (rename a binder when it would capture a free variable of the argument) and ALPHA-equivalence.

use std::collections::BTreeSet;

// ------------------------------------------------------------------ named terms
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum T {
    V(String),
    L(String, Box<T>),
    A(Box<T>, Box<T>),
}
pub(crate) fn var(s: &str) -> T {
    T::V(s.to_string())
}
pub(crate) fn lam(x: &str, b: T) -> T {
    T::L(x.to_string(), Box::new(b))
}
pub(crate) fn app(f: T, a: T) -> T {
    T::A(Box::new(f), Box::new(a))
}
pub(crate) fn size(t: &T) -> usize {
    match t {
        T::V(_) => 1,
        T::L(_, b) => 1 + size(b),
        T::A(f, a) => 1 + size(f) + size(a),
    }
}

/// `\x. b` (extends as far right as possible); application is left-associative. Lambdas as function or argument get parens.
pub(crate) fn show(t: &T) -> String {
    fn go(t: &T, prec: u8) -> String {
        match t {
            T::V(x) => x.clone(),
            T::L(x, b) => {
                let s = format!("\\{x}. {}", go(b, 0));
                if prec > 0 { format!("({s})") } else { s }
            }
            T::A(f, a) => {
                let s = format!("{} {}", go(f, 1), go(a, 2));
                if prec > 1 { format!("({s})") } else { s }
            }
        }
    }
    go(t, 0)
}

// ------------------------------------------------------------------ free variables, substitution, alpha
pub(crate) fn fv(t: &T) -> BTreeSet<String> {
    match t {
        T::V(x) => BTreeSet::from([x.clone()]),
        T::L(x, b) => {
            let mut s = fv(b);
            s.remove(x);
            s
        }
        T::A(f, a) => {
            let mut s = fv(f);
            s.extend(fv(a));
            s
        }
    }
}
fn fresh(base: &str, avoid: &BTreeSet<String>) -> String {
    let mut n = format!("{base}'");
    while avoid.contains(&n) {
        n.push('\'');
    }
    n
}
/// `t[x := s]` without capturing: if descending under binder `y` where `y` is free in `s`, first rename `y`.
/// The rename is only needed when `x` actually occurs in the body; skipping it otherwise keeps terms small.
pub(crate) fn subst(t: &T, x: &str, s: &T) -> T {
    match t {
        T::V(y) => {
            if y == x {
                s.clone()
            } else {
                t.clone()
            }
        }
        T::A(f, a) => app(subst(f, x, s), subst(a, x, s)),
        T::L(y, b) => {
            if y == x {
                return t.clone();
            }
            let fb = fv(b);
            if !fb.contains(x) {
                return t.clone();
            }
            let fs = fv(s);
            if fs.contains(y) {
                let mut avoid = fs;
                avoid.extend(fb);
                avoid.insert(x.to_string());
                let y2 = fresh(y, &avoid);
                let renamed = subst(b, y, &var(&y2));
                T::L(y2, Box::new(subst(&renamed, x, s)))
            } else {
                T::L(y.clone(), Box::new(subst(b, x, s)))
            }
        }
    }
}
pub(crate) fn alpha_eq(a: &T, b: &T) -> bool {
    fn go<'a>(a: &'a T, b: &'a T, ea: &mut Vec<&'a str>, eb: &mut Vec<&'a str>) -> bool {
        match (a, b) {
            (T::V(x), T::V(y)) => {
                let (px, py) = (
                    ea.iter().rposition(|n| n == x),
                    eb.iter().rposition(|n| n == y),
                );
                match (px, py) {
                    (Some(i), Some(j)) => i == j, // bound by the same-depth binder
                    (None, None) => x == y,       // both free: names must match
                    _ => false,
                }
            }
            (T::L(x, p), T::L(y, q)) => {
                ea.push(x);
                eb.push(y);
                let r = go(p, q, ea, eb);
                ea.pop();
                eb.pop();
                r
            }
            (T::A(f, p), T::A(g, q)) => go(f, g, ea, eb) && go(p, q, ea, eb),
            _ => false,
        }
    }
    go(a, b, &mut vec![], &mut vec![])
}
/// Consistently rename every binder to a globally fresh name: an alpha-variant of `t`.
pub(crate) fn alpha_variant(t: &T, env: &mut Vec<(String, String)>, n: &mut usize) -> T {
    match t {
        T::V(x) => match env.iter().rev().find(|(o, _)| o == x) {
            Some((_, nn)) => var(nn),
            None => t.clone(),
        },
        T::L(x, b) => {
            *n += 1;
            let nn = format!("w{n}");
            env.push((x.clone(), nn.clone()));
            let b2 = alpha_variant(b, env, n);
            env.pop();
            lam(&nn, b2)
        }
        T::A(f, a) => app(alpha_variant(f, env, n), alpha_variant(a, env, n)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitution_renames_a_binder_that_would_capture() {
        // (\y. x z)[x := y]: the binder y must be renamed, or the free y of the argument would be captured.
        let t = lam("y", app(var("x"), var("z")));
        let r = subst(&t, "x", &var("y"));
        assert!(alpha_eq(&r, &lam("w", app(var("y"), var("z")))));
        assert!(!alpha_eq(&r, &lam("y", app(var("y"), var("z")))));
    }

    #[test]
    fn substitution_stops_at_a_binder_of_the_same_name() {
        let t = lam("x", var("x"));
        assert_eq!(subst(&t, "x", &var("q")), t);
    }

    #[test]
    fn free_variables_skip_bound_ones() {
        let t = app(lam("x", app(var("x"), var("y"))), var("z"));
        let got: Vec<String> = fv(&t).into_iter().collect();
        assert_eq!(got, ["y", "z"]);
    }

    #[test]
    fn printing_puts_parentheses_only_where_needed() {
        let t = app(app(var("f"), lam("x", var("x"))), app(var("g"), var("y")));
        assert_eq!(show(&t), r"f (\x. x) (g y)");
    }
}
