//! Part A, the CORE: fully annotated System F with records and subtyping. Checking is pure synthesis, because every
//! binder states its type. Small-step call-by-value semantics. Simple enough to trust, so it is the oracle.

use crate::terms::{E, bx, eapp, show_e, subst_e, subst_ty_e};
use crate::types::{R, Ty, forall, fresh_name, fun, show_ty, subst_ty};

pub(crate) fn sub_core(a: &Ty, b: &Ty) -> bool {
    match (a, b) {
        (_, Ty::Top) | (Ty::Int, Ty::Int) | (Ty::Bool, Ty::Bool) => true,
        (Ty::Var(x), Ty::Var(y)) => x == y,
        // contravariant argument, covariant result
        (Ty::Fun(a1, a2), Ty::Fun(b1, b2)) => sub_core(b1, a1) && sub_core(a2, b2),
        // width: every field of the supertype exists; depth: and is a subtype
        (Ty::Rec(fa), Ty::Rec(fb)) => fb
            .iter()
            .all(|(l, tb)| fa.get(l).is_some_and(|ta| sub_core(ta, tb))),
        (Ty::Forall(x, p), Ty::Forall(y, q)) => {
            let z = Ty::Var(fresh_name("sk"));
            sub_core(&subst_ty(p, x, &z), &subst_ty(q, y, &z))
        }
        _ => false,
    }
}
pub(crate) fn core_ty(env: &[(String, Ty)], e: &E) -> R<Ty> {
    match e {
        E::Int(_) => Ok(Ty::Int),
        E::Bool(_) => Ok(Ty::Bool),
        E::Var(x) => env
            .iter()
            .rev()
            .find(|(n, _)| n == x)
            .map(|(_, t)| t.clone())
            .ok_or(format!("unbound variable `{x}`")),
        E::Lam(x, Some(a), b) => {
            let mut env2 = env.to_vec();
            env2.push((x.clone(), a.clone()));
            Ok(fun(a.clone(), core_ty(&env2, b)?))
        }
        E::Lam(_, None, _) => Err("core System F needs a parameter annotation".into()),
        E::App(f, a) => match core_ty(env, f)? {
            Ty::Fun(p, r) => {
                let ta = core_ty(env, a)?;
                if sub_core(&ta, &p) {
                    Ok(*r)
                } else {
                    Err(format!(
                        "argument {} is not a subtype of {}",
                        show_ty(&ta),
                        show_ty(&p)
                    ))
                }
            }
            t => Err(format!("not a function: {}", show_ty(&t))),
        },
        E::TLam(a, b) => Ok(forall(a, core_ty(env, b)?)),
        E::TApp(f, t) => match core_ty(env, f)? {
            Ty::Forall(x, b) => Ok(subst_ty(&b, &x, t)),
            t => Err(format!("not polymorphic: {}", show_ty(&t))),
        },
        E::Ann(x, t) => {
            let tx = core_ty(env, x)?;
            if sub_core(&tx, t) {
                Ok(t.clone())
            } else {
                Err("annotation mismatch".into())
            }
        }
        E::Rec(fs) => Ok(Ty::Rec(
            fs.iter()
                .map(|(l, x)| Ok((l.clone(), core_ty(env, x)?)))
                .collect::<R<_>>()?,
        )),
        E::Proj(x, l) => match core_ty(env, x)? {
            Ty::Rec(m) => m.get(l).cloned().ok_or(format!("no field `{l}`")),
            t => Err(format!("not a record: {}", show_ty(&t))),
        },
        E::If(c, t, f) => {
            if core_ty(env, c)? != Ty::Bool {
                return Err("condition must be Bool".into());
            }
            let (tt, tf) = (core_ty(env, t)?, core_ty(env, f)?);
            if sub_core(&tf, &tt) {
                Ok(tt)
            } else if sub_core(&tt, &tf) {
                Ok(tf)
            } else {
                Err("branches have unrelated types".into())
            }
        }
        E::Inc(x) => {
            if core_ty(env, x)? == Ty::Int {
                Ok(Ty::Int)
            } else {
                Err("inc needs Int".into())
            }
        }
    }
}
pub(crate) fn is_val(e: &E) -> bool {
    match e {
        E::Int(_) | E::Bool(_) | E::Lam(..) | E::TLam(..) => true,
        E::Rec(fs) => fs.iter().all(|(_, x)| is_val(x)),
        _ => false,
    }
}
/// One call-by-value step (left to right). Does not reduce under `\` or `/\`.
pub(crate) fn step(e: &E) -> Option<E> {
    match e {
        E::App(f, a) => {
            if !is_val(f) {
                return step(f).map(|f2| eapp(f2, (**a).clone()));
            }
            if !is_val(a) {
                return step(a).map(|a2| eapp((**f).clone(), a2));
            }
            match &**f {
                E::Lam(x, _, b) => Some(subst_e(b, x, a)),
                _ => None,
            }
        }
        E::TApp(f, t) => match &**f {
            E::TLam(a, b) => Some(subst_ty_e(b, a, t)),
            _ => step(f).map(|f2| E::TApp(bx(f2), t.clone())),
        },
        E::Ann(x, t) => {
            if is_val(x) {
                Some((**x).clone())
            } else {
                step(x).map(|x2| E::Ann(bx(x2), t.clone()))
            }
        }
        E::Rec(fs) => {
            let i = fs.iter().position(|(_, x)| !is_val(x))?;
            let mut fs2 = fs.clone();
            fs2[i].1 = step(&fs[i].1)?;
            Some(E::Rec(fs2))
        }
        E::Proj(x, l) => match &**x {
            E::Rec(fs) if is_val(x) => fs.iter().find(|(n, _)| n == l).map(|(_, v)| v.clone()),
            _ => step(x).map(|x2| E::Proj(bx(x2), l.clone())),
        },
        E::If(c, t, f) => match &**c {
            E::Bool(b) => Some(if *b { (**t).clone() } else { (**f).clone() }),
            _ => step(c).map(|c2| E::If(bx(c2), t.clone(), f.clone())),
        },
        E::Inc(x) => match &**x {
            E::Int(n) => Some(E::Int(n + 1)),
            _ => step(x).map(|x2| E::Inc(bx(x2))),
        },
        _ => None,
    }
}
pub(crate) fn eval(e: &E, fuel: usize) -> R<E> {
    let mut cur = e.clone();
    for _ in 0..fuel {
        if is_val(&cur) {
            return Ok(cur);
        }
        cur = step(&cur).ok_or_else(|| format!("STUCK: {}", show_e(&cur)))?;
    }
    Err("out of fuel".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{pe, pty};

    #[test]
    fn functions_are_contravariant_in_the_argument() {
        assert!(sub_core(
            &pty("{a: Int} -> Int"),
            &pty("{a: Int, b: Int} -> Top")
        ));
        assert!(!sub_core(
            &pty("{a: Int, b: Int} -> Int"),
            &pty("{a: Int} -> Int")
        ));
    }

    #[test]
    fn the_core_needs_every_lambda_annotated() {
        assert!(core_ty(&[], &pe(r"\x. x")).is_err());
        assert_eq!(
            core_ty(&[], &pe(r"\x:Int. inc x")).unwrap(),
            pty("Int -> Int")
        );
    }

    #[test]
    fn evaluation_is_call_by_value_to_a_value() {
        assert_eq!(eval(&pe(r"(\x:Int. inc x) 41"), 100).unwrap(), E::Int(42));
        assert_eq!(
            eval(&pe(r"({a = 1, b = true}).b"), 100).unwrap(),
            E::Bool(true)
        );
        assert!(is_val(&pe(r"/\a. \x:a. x")));
    }
}
