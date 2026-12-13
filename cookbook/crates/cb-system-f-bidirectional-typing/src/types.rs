//! Types: Int, Bool, Top, functions, records, `forall`, rigid type variables and the existentials `^a` of the
//! bidirectional checker. Substitution avoids capture with fresh names; equality is up to renaming of bound
//! variables; `show_norm` prints a type with its existentials renamed in order, so output is stable.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

pub(crate) type R<T> = Result<T, String>;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ty {
    Int,
    Bool,
    Top,
    Var(String),
    Ex(usize),
    Fun(Box<Ty>, Box<Ty>),
    Forall(String, Box<Ty>),
    Rec(BTreeMap<String, Ty>),
}
pub(crate) fn fun(a: Ty, b: Ty) -> Ty {
    Ty::Fun(Box::new(a), Box::new(b))
}
pub(crate) fn forall(a: &str, b: Ty) -> Ty {
    Ty::Forall(a.to_string(), Box::new(b))
}
pub(crate) fn tvar(a: &str) -> Ty {
    Ty::Var(a.to_string())
}
pub(crate) fn rec_ty(fs: Vec<(&str, Ty)>) -> Ty {
    Ty::Rec(fs.into_iter().map(|(l, t)| (l.to_string(), t)).collect())
}
static COUNTER: AtomicUsize = AtomicUsize::new(0);
pub(crate) fn fresh_name(base: &str) -> String {
    format!("{base}${}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

pub(crate) fn fv_ty(t: &Ty, out: &mut BTreeSet<String>) {
    match t {
        Ty::Var(x) => {
            out.insert(x.clone());
        }
        Ty::Fun(a, b) => {
            fv_ty(a, out);
            fv_ty(b, out);
        }
        Ty::Forall(x, b) => {
            let mut inner = BTreeSet::new();
            fv_ty(b, &mut inner);
            inner.remove(x);
            out.extend(inner);
        }
        Ty::Rec(m) => m.values().for_each(|t| fv_ty(t, out)),
        _ => {}
    }
}
pub(crate) fn ex_ids(t: &Ty, out: &mut Vec<usize>) {
    match t {
        Ty::Ex(n) => out.push(*n),
        Ty::Fun(a, b) => {
            ex_ids(a, out);
            ex_ids(b, out);
        }
        Ty::Forall(_, b) => ex_ids(b, out),
        Ty::Rec(m) => m.values().for_each(|t| ex_ids(t, out)),
        _ => {}
    }
}
/// `t[a := s]`, renaming a binder that would capture a free variable of `s`.
pub(crate) fn subst_ty(t: &Ty, a: &str, s: &Ty) -> Ty {
    match t {
        Ty::Var(x) if x == a => s.clone(),
        Ty::Fun(p, q) => fun(subst_ty(p, a, s), subst_ty(q, a, s)),
        Ty::Rec(m) => Ty::Rec(
            m.iter()
                .map(|(l, t)| (l.clone(), subst_ty(t, a, s)))
                .collect(),
        ),
        Ty::Forall(x, b) => {
            if x == a {
                return t.clone();
            }
            let mut fs = BTreeSet::new();
            fv_ty(s, &mut fs);
            if fs.contains(x) {
                let x2 = fresh_name(x);
                let b2 = subst_ty(b, x, &Ty::Var(x2.clone()));
                Ty::Forall(x2, Box::new(subst_ty(&b2, a, s)))
            } else {
                Ty::Forall(x.clone(), Box::new(subst_ty(b, a, s)))
            }
        }
        _ => t.clone(),
    }
}
/// Alpha-equivalence of types.
pub(crate) fn ty_eq(a: &Ty, b: &Ty) -> bool {
    fn go<'a>(a: &'a Ty, b: &'a Ty, ea: &mut Vec<&'a str>, eb: &mut Vec<&'a str>) -> bool {
        match (a, b) {
            (Ty::Var(x), Ty::Var(y)) => match (
                ea.iter().rposition(|n| n == x),
                eb.iter().rposition(|n| n == y),
            ) {
                (Some(i), Some(j)) => i == j,
                (None, None) => x == y,
                _ => false,
            },
            (Ty::Fun(p, q), Ty::Fun(r, s)) => go(p, r, ea, eb) && go(q, s, ea, eb),
            (Ty::Forall(x, p), Ty::Forall(y, q)) => {
                ea.push(x);
                eb.push(y);
                let r = go(p, q, ea, eb);
                ea.pop();
                eb.pop();
                r
            }
            (Ty::Rec(m), Ty::Rec(n)) => {
                m.len() == n.len()
                    && m.iter()
                        .all(|(l, t)| n.get(l).is_some_and(|u| go(t, u, ea, eb)))
            }
            _ => a == b,
        }
    }
    go(a, b, &mut vec![], &mut vec![])
}
pub(crate) fn show_ty(t: &Ty) -> String {
    fn go(t: &Ty, prec: u8) -> String {
        match t {
            Ty::Int => "Int".into(),
            Ty::Bool => "Bool".into(),
            Ty::Top => "Top".into(),
            Ty::Var(x) => x.split('$').next().unwrap().to_string(),
            Ty::Ex(n) => format!("^{n}"),
            Ty::Fun(a, b) => {
                let s = format!("{} -> {}", go(a, 1), go(b, 0));
                if prec > 0 { format!("({s})") } else { s }
            }
            Ty::Forall(x, b) => {
                let s = format!("forall {}. {}", x.split('$').next().unwrap(), go(b, 0));
                if prec > 0 { format!("({s})") } else { s }
            }
            Ty::Rec(m) => format!(
                "{{{}}}",
                m.iter()
                    .map(|(l, t)| format!("{l}: {}", go(t, 0)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
    go(t, 0)
}
/// Existentials renamed `^a ^b ..` by first appearance so output does not depend on a global counter.
pub(crate) fn show_norm(t: &Ty) -> String {
    let mut ids = vec![];
    ex_ids(t, &mut ids);
    let mut seen: Vec<usize> = vec![];
    for i in ids {
        if !seen.contains(&i) {
            seen.push(i);
        }
    }
    let mut t2 = t.clone();
    fn rename(t: &mut Ty, seen: &[usize]) {
        match t {
            Ty::Ex(n) => {
                *t = Ty::Var(format!(
                    "^{}",
                    (b'a' + seen.iter().position(|s| s == n).unwrap() as u8) as char
                ))
            }
            Ty::Fun(a, b) => {
                rename(a, seen);
                rename(b, seen);
            }
            Ty::Forall(_, b) => rename(b, seen),
            Ty::Rec(m) => m.values_mut().for_each(|t| rename(t, seen)),
            _ => {}
        }
    }
    rename(&mut t2, &seen);
    show_ty(&t2)
}
pub(crate) fn mono(t: &Ty) -> bool {
    match t {
        Ty::Forall(..) => false,
        Ty::Fun(a, b) => mono(a) && mono(b),
        Ty::Rec(m) => m.values().all(mono),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_are_equal_up_to_the_names_of_bound_variables() {
        let id_a = forall("a", fun(tvar("a"), tvar("a")));
        let id_b = forall("b", fun(tvar("b"), tvar("b")));
        assert!(ty_eq(&id_a, &id_b));
        assert!(!ty_eq(&id_a, &forall("a", fun(tvar("a"), Ty::Int))));
    }

    #[test]
    fn substitution_never_captures_a_free_variable() {
        // (forall b. a -> b)[a := b] must not become forall b. b -> b
        let t = forall("b", fun(tvar("a"), tvar("b")));
        let s = subst_ty(&t, "a", &tvar("b"));
        assert!(
            !ty_eq(&s, &forall("b", fun(tvar("b"), tvar("b")))),
            "{}",
            show_ty(&s)
        );
        let mut free = BTreeSet::new();
        fv_ty(&s, &mut free);
        assert_eq!(free, BTreeSet::from(["b".to_string()]));
    }

    #[test]
    fn only_quantifier_free_types_are_monotypes() {
        assert!(mono(&fun(Ty::Int, rec_ty(vec![("a", Ty::Bool)]))));
        assert!(!mono(&fun(Ty::Int, forall("a", tvar("a")))));
    }
}
