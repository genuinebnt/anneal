//! De Bruijn terms: a variable is the number of binders between it and its binder. Alpha-equivalent terms are
//! literally `==`, and substitution needs `shift` instead of fresh names.

use crate::named::{T, app, lam, var};

// ------------------------------------------------------------------ de Bruijn terms
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum D {
    V(usize),
    L(Box<D>),
    A(Box<D>, Box<D>),
}
pub(crate) fn dsize(d: &D) -> usize {
    match d {
        D::V(_) => 1,
        D::L(b) => 1 + dsize(b),
        D::A(f, a) => 1 + dsize(f) + dsize(a),
    }
}
/// Free variables get indices past the binders, in order of first appearance (`free` is the naming context).
pub(crate) fn to_db(t: &T, bound: &mut Vec<String>, free: &mut Vec<String>) -> D {
    match t {
        T::V(x) => match bound.iter().rposition(|n| n == x) {
            Some(p) => D::V(bound.len() - 1 - p),
            None => {
                let p = free.iter().position(|n| n == x).unwrap_or_else(|| {
                    free.push(x.clone());
                    free.len() - 1
                });
                D::V(bound.len() + p)
            }
        },
        T::L(x, b) => {
            bound.push(x.clone());
            let r = D::L(Box::new(to_db(b, bound, free)));
            bound.pop();
            r
        }
        T::A(f, a) => D::A(
            Box::new(to_db(f, bound, free)),
            Box::new(to_db(a, bound, free)),
        ),
    }
}
pub(crate) fn db(t: &T) -> D {
    to_db(t, &mut vec![], &mut vec![])
}
/// Binder names are `x<depth>`, unique along any path, so no capture can happen when reading back.
pub(crate) fn from_db(d: &D, depth: usize, free: &[String]) -> T {
    match d {
        D::V(i) if *i < depth => var(&format!("x{}", depth - 1 - i)),
        D::V(i) => var(&free[i - depth]),
        D::L(b) => lam(&format!("x{depth}"), from_db(b, depth + 1, free)),
        D::A(f, a) => app(from_db(f, depth, free), from_db(a, depth, free)),
    }
}
/// Add `k` to every free index (>= cutoff `c`).
pub(crate) fn shift(d: &D, c: usize, k: isize) -> D {
    match d {
        D::V(i) => D::V(if *i >= c {
            (*i as isize + k) as usize
        } else {
            *i
        }),
        D::L(b) => D::L(Box::new(shift(b, c + 1, k))),
        D::A(f, a) => D::A(Box::new(shift(f, c, k)), Box::new(shift(a, c, k))),
    }
}
fn subst_db(d: &D, j: usize, s: &D) -> D {
    match d {
        D::V(i) => {
            if *i == j {
                s.clone()
            } else {
                d.clone()
            }
        }
        D::L(b) => D::L(Box::new(subst_db(b, j + 1, &shift(s, 0, 1)))),
        D::A(f, a) => D::A(Box::new(subst_db(f, j, s)), Box::new(subst_db(a, j, s))),
    }
}
/// `(\. b) a`: put `a` (shifted up under the binder) at index 0, then shift everything down because the binder is gone.
pub(crate) fn beta_db(b: &D, a: &D) -> D {
    shift(&subst_db(b, 0, &shift(a, 0, 1)), 0, -1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::pt;

    #[test]
    fn alpha_equivalent_terms_get_the_same_indices() {
        assert_eq!(db(&pt(r"\a b. a")), db(&pt(r"\x y. x")));
        assert_ne!(db(&pt(r"\a b. a")), db(&pt(r"\a b. b")));
    }

    #[test]
    fn beta_shifts_the_argument_under_binders() {
        // (\x. \y. x) z: the free z (index 0 outside) must still be free under the new binder (index 1).
        let D::A(f, a) = db(&pt(r"(\x. \y. x) z")) else {
            panic!("an application")
        };
        let D::L(b) = *f else { panic!("a lambda") };
        assert_eq!(beta_db(&b, &a), D::L(Box::new(D::V(1))));
    }
}
