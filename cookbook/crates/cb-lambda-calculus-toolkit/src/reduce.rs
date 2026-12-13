//! The reducer: four strategies on named terms, the two deep ones again on de Bruijn terms (they must take exactly
//! the same steps), and a random-redex strategy for the Church-Rosser test. Every run counts steps and size and gives up
//! with `Out::Fuel`.

use crate::debruijn::{D, beta_db, dsize};
use crate::named::{T, app, lam, size, subst};
use crate::random::Rng;

// ------------------------------------------------------------------ strategies and the reducer
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Strat {
    Normal,
    Applicative,
    ByName,
    ByValue,
}
#[derive(Debug, PartialEq, Clone)]
pub(crate) enum Out<X> {
    Done(X, usize),
    Fuel(usize),
}
pub(crate) fn is_lam(t: &T) -> bool {
    matches!(t, T::L(..))
}
fn ap2(f: Option<T>, a: &T) -> Option<T> {
    f.map(|f| app(f, a.clone()))
}
pub(crate) fn step(t: &T, s: Strat) -> Option<T> {
    let deep = matches!(s, Strat::Normal | Strat::Applicative); // weak strategies never look under a lambda
    match t {
        T::V(_) => None,
        T::L(x, b) => {
            if deep {
                step(b, s).map(|b2| lam(x, b2))
            } else {
                None
            }
        }
        T::A(f, a) => match s {
            Strat::Normal => match &**f {
                T::L(x, b) => Some(subst(b, x, a)),
                _ => ap2(step(f, s), a).or_else(|| step(a, s).map(|a2| app((**f).clone(), a2))),
            },
            Strat::Applicative => ap2(step(f, s), a)
                .or_else(|| step(a, s).map(|a2| app((**f).clone(), a2)))
                .or_else(|| match &**f {
                    T::L(x, b) => Some(subst(b, x, a)),
                    _ => None,
                }),
            Strat::ByName => match &**f {
                T::L(x, b) => Some(subst(b, x, a)),
                _ => ap2(step(f, s), a),
            },
            Strat::ByValue => {
                if !is_lam(f) {
                    ap2(step(f, s), a)
                } else if !is_lam(a) {
                    step(a, s).map(|a2| app((**f).clone(), a2))
                } else if let T::L(x, b) = &**f {
                    Some(subst(b, x, a))
                } else {
                    None
                }
            }
        },
    }
}
pub(crate) fn run(t: &T, s: Strat, fuel: usize, max_size: usize) -> Out<T> {
    let (mut cur, mut n) = (t.clone(), 0);
    loop {
        match step(&cur, s) {
            None => return Out::Done(cur, n),
            Some(nx) => {
                n += 1;
                if n > fuel || size(&nx) > max_size {
                    return Out::Fuel(n);
                }
                cur = nx;
            }
        }
    }
}
/// The same two deep strategies on de Bruijn terms; must mirror `step` exactly.
fn step_db(d: &D, applicative: bool) -> Option<D> {
    match d {
        D::V(_) => None,
        D::L(b) => step_db(b, applicative).map(|b2| D::L(Box::new(b2))),
        D::A(f, a) => {
            let in_f = |f2: D| D::A(Box::new(f2), a.clone());
            let in_a = |a2: D| D::A(f.clone(), Box::new(a2));
            let contract = || {
                if let D::L(b) = &**f {
                    Some(beta_db(b, a))
                } else {
                    None
                }
            };
            if applicative {
                step_db(f, true)
                    .map(in_f)
                    .or_else(|| step_db(a, true).map(in_a))
                    .or_else(contract)
            } else {
                contract()
                    .or_else(|| step_db(f, false).map(in_f))
                    .or_else(|| step_db(a, false).map(in_a))
            }
        }
    }
}
pub(crate) fn run_db(d: &D, applicative: bool, fuel: usize, max_size: usize) -> Out<D> {
    let (mut cur, mut n) = (d.clone(), 0);
    loop {
        match step_db(&cur, applicative) {
            None => return Out::Done(cur, n),
            Some(nx) => {
                n += 1;
                if n > fuel || dsize(&nx) > max_size {
                    return Out::Fuel(n);
                }
                cur = nx;
            }
        }
    }
}

/// Number of beta-redexes in `t`, and contraction of the n-th one in preorder: lets a test pick a RANDOM redex each step.
fn count_redexes(t: &T) -> usize {
    match t {
        T::V(_) => 0,
        T::L(_, b) => count_redexes(b),
        T::A(f, a) => usize::from(is_lam(f)) + count_redexes(f) + count_redexes(a),
    }
}
fn contract_nth(t: &T, n: &mut usize) -> Option<T> {
    match t {
        T::V(_) => None,
        T::L(x, b) => contract_nth(b, n).map(|b2| lam(x, b2)),
        T::A(f, a) => {
            if let T::L(x, b) = &**f {
                if *n == 0 {
                    return Some(subst(b, x, a));
                }
                *n -= 1;
            }
            if let Some(f2) = contract_nth(f, n) {
                return Some(app(f2, (**a).clone()));
            }
            contract_nth(a, n).map(|a2| app((**f).clone(), a2))
        }
    }
}
pub(crate) fn run_random(t: &T, rng: &mut Rng, fuel: usize, max_size: usize) -> Out<T> {
    let (mut cur, mut n) = (t.clone(), 0);
    loop {
        let c = count_redexes(&cur);
        if c == 0 {
            return Out::Done(cur, n);
        }
        let mut k = rng.below(c);
        cur = contract_nth(&cur, &mut k).expect("counted redex exists");
        n += 1;
        if n > fuel || size(&cur) > max_size {
            return Out::Fuel(n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::pt;

    #[test]
    fn normal_order_finds_a_normal_form_applicative_order_misses() {
        let t = pt(r"(\x y. y) ((\x. x x) (\x. x x))");
        assert!(matches!(run(&t, Strat::Normal, 100, 1000), Out::Done(_, 1)));
        assert!(matches!(
            run(&t, Strat::Applicative, 100, 1000),
            Out::Fuel(_)
        ));
    }

    #[test]
    fn weak_strategies_never_reduce_under_a_lambda() {
        let t = pt(r"\x. (\y. y) x");
        assert_eq!(step(&t, Strat::ByName), None);
        assert_eq!(step(&t, Strat::ByValue), None);
        assert_eq!(step(&t, Strat::Normal), Some(pt(r"\x. x")));
    }

    #[test]
    fn the_random_strategy_counts_every_redex() {
        assert_eq!(count_redexes(&pt(r"(\x. x) ((\y. y) z)")), 2);
        assert_eq!(count_redexes(&pt(r"\x. x")), 0);
    }
}
