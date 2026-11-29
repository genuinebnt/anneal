//! Definitional equality. `unify` compares two values structurally, with eta for functions, and solves a hole on
//! the way. `solve` scope-checks a solution first (every variable in scope where the hole was made, and no occurs);
//! `zonk` replaces solved holes in a finished term.

use std::rc::Rc;

use crate::core::{R, Tm, app_tm};
use crate::nbe::{Head, METAS, Val, app, force, meta_lvl, meta_sol, quote, var};

/// Definitional equality, solving metavariables on the way. Functions are compared by eta.
pub(crate) fn unify(lvl: usize, a: &Val, b: &Val) -> R<()> {
    let (a, b) = (force(a), force(b));
    match (&a, &b) {
        (Val::Neu(Head::Meta(m), sp), other) if sp.is_empty() => solve(lvl, *m, other),
        (other, Val::Neu(Head::Meta(m), sp)) if sp.is_empty() => solve(lvl, *m, other),
        (Val::Lam(_, c1), Val::Lam(_, c2)) => {
            unify(lvl + 1, &c1.apply(var(lvl)), &c2.apply(var(lvl)))
        }
        (Val::Lam(_, c), other) | (other, Val::Lam(_, c)) => {
            unify(lvl + 1, &c.apply(var(lvl)), &app(other.clone(), var(lvl)))
        }
        (Val::Pi(_, a1, c1), Val::Pi(_, a2, c2)) => {
            unify(lvl, a1, a2)?;
            unify(lvl + 1, &c1.apply(var(lvl)), &c2.apply(var(lvl)))
        }
        (Val::Ty, Val::Ty) => Ok(()),
        (Val::Prim(p, xs), Val::Prim(q, ys)) if p == q && xs.len() == ys.len() => {
            xs.iter().zip(ys).try_for_each(|(x, y)| unify(lvl, x, y))
        }
        (Val::Neu(h1, s1), Val::Neu(h2, s2)) if s1.len() == s2.len() => {
            match (h1, h2) {
                (Head::Lvl(x), Head::Lvl(y)) if x == y => {}
                (Head::Stuck(p, xs), Head::Stuck(q, ys)) if p == q => {
                    xs.iter().zip(ys).try_for_each(|(x, y)| unify(lvl, x, y))?
                }
                (Head::Meta(x), Head::Meta(y)) if x == y => {}
                _ => return Err("different heads".into()),
            }
            s1.iter().zip(s2).try_for_each(|(x, y)| unify(lvl, x, y))
        }
        (Val::Neu(Head::Meta(_), _), _) | (_, Val::Neu(Head::Meta(_), _)) => Err(
            "unsupported: a metavariable applied to arguments (needs pattern unification)".into(),
        ),
        _ => Err("the two values are not convertible".into()),
    }
}
fn scope_check(t: &Tm, depth: usize, now: usize, m: usize, m_lvl: usize) -> R<()> {
    match t {
        Tm::V(i) if *i >= depth => {
            let level = now + depth - 1 - i;
            if level < m_lvl {
                Ok(())
            } else {
                Err("scope check failed: the solution mentions a variable that is not in scope where the hole was created".into())
            }
        }
        Tm::Meta(m2) => {
            if *m2 == m {
                Err("occurs check: a hole cannot be solved by a term that contains itself".into())
            } else if meta_lvl(*m2) > m_lvl {
                Err("scope check failed: the solution mentions a hole from a deeper scope".into())
            } else {
                Ok(())
            }
        }
        Tm::Lam(_, b) => scope_check(b, depth + 1, now, m, m_lvl),
        Tm::App(f, a) => {
            scope_check(f, depth, now, m, m_lvl).and_then(|_| scope_check(a, depth, now, m, m_lvl))
        }
        Tm::Pi(_, a, b) => scope_check(a, depth, now, m, m_lvl)
            .and_then(|_| scope_check(b, depth + 1, now, m, m_lvl)),
        Tm::Let(_, d, b) => scope_check(d, depth, now, m, m_lvl)
            .and_then(|_| scope_check(b, depth + 1, now, m, m_lvl)),
        _ => Ok(()),
    }
}
fn solve(lvl: usize, m: usize, v: &Val) -> R<()> {
    if let Val::Neu(Head::Meta(m2), sp) = v
        && *m2 == m
        && sp.is_empty()
    {
        return Ok(());
    }
    scope_check(&quote(lvl, v), 0, lvl, m, meta_lvl(m))?;
    METAS.with(|ms| ms.borrow_mut()[m].sol = Some(v.clone()));
    Ok(())
}

/// Replace solved metas by their solutions; an unsolved meta is an error.
pub(crate) fn zonk(lvl: usize, t: &Tm) -> R<Tm> {
    Ok(match t {
        Tm::Meta(m) => match meta_sol(*m) {
            Some(v) => zonk(lvl, &quote(lvl, &v))?,
            None => {
                return Err("unsolved hole `_`: add an explicit argument or an annotation".into());
            }
        },
        Tm::Lam(n, b) => Tm::Lam(n.clone(), Rc::new(zonk(lvl + 1, b)?)),
        Tm::App(f, a) => app_tm(zonk(lvl, f)?, zonk(lvl, a)?),
        Tm::Pi(n, a, b) => Tm::Pi(
            n.clone(),
            Box::new(zonk(lvl, a)?),
            Rc::new(zonk(lvl + 1, b)?),
        ),
        Tm::Let(n, d, b) => Tm::Let(
            n.clone(),
            Box::new(zonk(lvl, d)?),
            Rc::new(zonk(lvl + 1, b)?),
        ),
        _ => t.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{lam_tm, prim};
    use crate::nbe::{eval, new_meta};

    #[test]
    fn eta_makes_a_function_equal_to_its_expansion() {
        let suc = eval(&[], &prim("suc"));
        let expanded = eval(&[], &lam_tm("n", app_tm(prim("suc"), Tm::V(0))));
        assert!(unify(0, &suc, &expanded).is_ok());
        assert!(unify(0, &expanded, &suc).is_ok());
    }

    #[test]
    fn two_different_variables_have_different_heads() {
        assert_eq!(unify(2, &var(0), &var(1)), Err("different heads".into()));
    }

    #[test]
    fn a_hole_is_solved_by_unification_and_zonked_away() {
        let m = new_meta(0);
        let nat = eval(&[], &prim("Nat"));
        unify(0, &Val::Neu(Head::Meta(m), vec![]), &nat).unwrap();
        assert_eq!(zonk(0, &Tm::Meta(m)), Ok(prim("Nat")));
    }
}
