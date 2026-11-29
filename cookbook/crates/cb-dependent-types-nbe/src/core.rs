//! The core syntax, with de Bruijn INDICES, and its printer. The primitives (Nat, Vec, Id and their constructors
//! and eliminators) have their types written as ordinary source text in `PRIM_TYPES`, checked once by the kernel.

use std::rc::Rc;
pub(crate) type R<T> = Result<T, String>;

/// (arity, is_eliminator). Constructors and type formers are stuck "canonical" values; eliminators compute.
pub(crate) fn prim_info(p: &str) -> (usize, bool) {
    match p {
        "Nat" | "zero" => (0, false),
        "suc" | "nil" => (1, false),
        "Vec" | "refl" => (2, false),
        "Id" => (3, false),
        "cons" => (4, false),
        "natrec" => (4, true),
        "vecrec" | "J" => (6, true),
        _ => panic!("unknown primitive {p}"),
    }
}
pub(crate) const PRIM_TYPES: &[(&str, &str)] = &[
    ("Nat", "Type"),
    ("zero", "Nat"),
    ("suc", "Nat -> Nat"),
    (
        "natrec",
        "(P : Nat -> Type) -> P zero -> ((k : Nat) -> P k -> P (suc k)) -> (n : Nat) -> P n",
    ),
    ("Vec", "Type -> Nat -> Type"),
    ("nil", "(A : Type) -> Vec A zero"),
    (
        "cons",
        "(A : Type) -> (n : Nat) -> A -> Vec A n -> Vec A (suc n)",
    ),
    (
        "vecrec",
        "(A : Type) -> (P : (n : Nat) -> Vec A n -> Type) -> P zero (nil A) -> ((n : Nat) -> (x : A) -> (xs : Vec A n) -> P n xs -> P (suc n) (cons A n x xs)) -> (n : Nat) -> (v : Vec A n) -> P n v",
    ),
    ("Id", "(A : Type) -> A -> A -> Type"),
    ("refl", "(A : Type) -> (a : A) -> Id A a a"),
    (
        "J",
        "(A : Type) -> (a : A) -> (P : (b : A) -> Id A a b -> Type) -> P a (refl A a) -> (b : A) -> (p : Id A a b) -> P b p",
    ),
];

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tm {
    V(usize),
    Lam(String, Rc<Tm>),
    App(Box<Tm>, Box<Tm>),
    Pi(String, Box<Tm>, Rc<Tm>),
    Ty,
    Prim(&'static str),
    Meta(usize),
    Let(String, Box<Tm>, Rc<Tm>),
}
pub(crate) fn app_tm(f: Tm, a: Tm) -> Tm {
    Tm::App(Box::new(f), Box::new(a))
}
pub(crate) fn lam_tm(n: &str, b: Tm) -> Tm {
    Tm::Lam(n.into(), Rc::new(b))
}
pub(crate) fn prim(p: &str) -> Tm {
    Tm::Prim(
        PRIM_TYPES
            .iter()
            .find(|(n, _)| *n == p)
            .expect("known primitive")
            .0,
    )
}
pub(crate) fn apps(f: Tm, args: Vec<Tm>) -> Tm {
    args.into_iter().fold(f, app_tm)
}
pub(crate) fn nat_lit(n: usize) -> Tm {
    (0..n).fold(prim("zero"), |t, _| app_tm(prim("suc"), t))
}

pub(crate) fn spine(t: &Tm) -> (&Tm, Vec<&Tm>) {
    let (mut h, mut args) = (t, vec![]);
    while let Tm::App(f, a) = h {
        args.push(&**a);
        h = f;
    }
    args.reverse();
    (h, args)
}

pub(crate) fn uses(t: &Tm, i: usize) -> bool {
    match t {
        Tm::V(j) => *j == i,
        Tm::Lam(_, b) => uses(b, i + 1),
        Tm::App(f, a) => uses(f, i) || uses(a, i),
        Tm::Pi(_, a, b) => uses(a, i) || uses(b, i + 1),
        Tm::Let(_, d, b) => uses(d, i) || uses(b, i + 1),
        _ => false,
    }
}
fn as_numeral(t: &Tm) -> Option<usize> {
    match t {
        Tm::Prim("zero") => Some(0),
        Tm::App(f, a) if matches!(**f, Tm::Prim("suc")) => as_numeral(a).map(|n| n + 1),
        _ => None,
    }
}
pub(crate) fn show_tm(names: &mut Vec<String>, t: &Tm, prec: u8) -> String {
    let paren = |s: String, need: bool| if need { format!("({s})") } else { s };
    if let Some(n) = as_numeral(t) {
        return n.to_string();
    }
    match t {
        Tm::V(i) => names
            .get(names.len().wrapping_sub(1 + i))
            .cloned()
            .unwrap_or_else(|| format!("#{i}")),
        Tm::Lam(n, b) => {
            names.push(n.clone());
            let s = format!("\\{n}. {}", show_tm(names, b, 0));
            names.pop();
            paren(s, prec > 0)
        }
        Tm::Pi(n, a, b) => {
            let dep = uses(b, 0);
            let dom = show_tm(names, a, if dep { 0 } else { 1 });
            names.push(n.clone());
            let cod = show_tm(names, b, 0);
            names.pop();
            paren(
                if dep {
                    format!("({n} : {dom}) -> {cod}")
                } else {
                    format!("{dom} -> {cod}")
                },
                prec > 0,
            )
        }
        Tm::App(..) => {
            let (h, args) = spine(t);
            let mut s = show_tm(names, h, 2);
            for a in args {
                s = format!("{s} {}", show_tm(names, a, 2));
            }
            paren(s, prec > 1)
        }
        Tm::Ty => "Type".into(),
        Tm::Prim(p) => p.to_string(),
        Tm::Meta(m) => format!("?{m}"),
        Tm::Let(n, d, b) => {
            let dd = show_tm(names, d, 0);
            names.push(n.clone());
            let s = format!("let {n} = {dd} in {}", show_tm(names, b, 0));
            names.pop();
            paren(s, prec > 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(t: &Tm) -> String {
        show_tm(&mut vec![], t, 0)
    }

    #[test]
    fn numerals_print_as_numbers() {
        assert_eq!(show(&nat_lit(3)), "3");
        assert_eq!(as_numeral(&app_tm(prim("suc"), Tm::Prim("Nat"))), None);
    }

    #[test]
    fn a_pi_prints_its_binder_only_when_the_result_uses_it() {
        let nat = || prim("Nat");
        let arrow = Tm::Pi("x".into(), Box::new(nat()), Rc::new(nat()));
        assert_eq!(show(&arrow), "Nat -> Nat");
        let vec_n = apps(prim("Vec"), vec![nat(), Tm::V(0)]);
        let dep = Tm::Pi("n".into(), Box::new(nat()), Rc::new(vec_n));
        assert_eq!(show(&dep), "(n : Nat) -> Vec Nat n");
    }

    #[test]
    fn indices_count_binders_outward() {
        // \x. \y. x: the inner x is index 1
        assert_eq!(show(&lam_tm("x", lam_tm("y", Tm::V(1)))), "\\x. \\y. x");
        assert!(uses(&lam_tm("y", Tm::V(1)), 0));
        assert!(!uses(&lam_tm("y", Tm::V(0)), 0));
    }
}
