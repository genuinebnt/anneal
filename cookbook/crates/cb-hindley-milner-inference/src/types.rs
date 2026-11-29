//! Types and type schemes. A `Ty::Var` is a unification variable, a `Ty::Gen` is a variable bound by a scheme's
//! `forall`. Printing names unresolved variables `a`, `b`, ... in order of first appearance.

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ty {
    Var(usize),   // unification variable
    Gen(usize),   // quantified variable inside a Scheme
    Rigid(usize), // opaque named type (only used by the test generator: behaves like a constant)
    Int,
    Bool,
    Fun(Box<Ty>, Box<Ty>),
    Pair(Box<Ty>, Box<Ty>),
    List(Box<Ty>),
}
pub(crate) fn fun(a: Ty, b: Ty) -> Ty {
    Ty::Fun(Box::new(a), Box::new(b))
}
pub(crate) fn pair(a: Ty, b: Ty) -> Ty {
    Ty::Pair(Box::new(a), Box::new(b))
}
pub(crate) fn list(a: Ty) -> Ty {
    Ty::List(Box::new(a))
}

#[derive(Clone, Debug)]
pub(crate) struct Scheme {
    pub(crate) n: usize,
    pub(crate) ty: Ty,
}

fn letter(i: usize) -> String {
    let c = (b'a' + (i % 26) as u8) as char;
    if i < 26 {
        c.to_string()
    } else {
        format!("{c}{}", i / 26)
    }
}

/// Names for unresolved variables, assigned by first appearance so messages read `a`, `b`, ... not `t4711`.
#[derive(Default)]
pub(crate) struct Names(HashMap<usize, usize>);

pub(crate) fn show_ty(t: &Ty, names: &mut Names, prec: u8) -> String {
    match t {
        Ty::Var(v) => {
            let next = names.0.len();
            letter(*names.0.entry(*v).or_insert(next))
        }
        Ty::Gen(i) | Ty::Rigid(i) => letter(*i),
        Ty::Int => "int".into(),
        Ty::Bool => "bool".into(),
        Ty::Pair(a, b) => format!("({}, {})", show_ty(a, names, 0), show_ty(b, names, 0)),
        Ty::List(a) => format!("[{}]", show_ty(a, names, 0)),
        Ty::Fun(a, b) => {
            let s = format!("{} -> {}", show_ty(a, names, 1), show_ty(b, names, 0));
            if prec > 0 { format!("({s})") } else { s }
        }
    }
}
pub(crate) fn show_scheme(s: &Scheme) -> String {
    let body = show_ty(&s.ty, &mut Names::default(), 0);
    if s.n == 0 {
        body
    } else {
        let vars: Vec<String> = (0..s.n).map(letter).collect();
        format!("forall {}. {body}", vars.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemes_name_their_variables_in_order() {
        let s = Scheme {
            n: 2,
            ty: fun(Ty::Gen(0), fun(Ty::Gen(1), Ty::Gen(0))),
        };
        assert_eq!(show_scheme(&s), "forall a b. a -> b -> a");
    }

    #[test]
    fn arrows_nest_to_the_right_and_parenthesise_on_the_left() {
        let t = fun(fun(Ty::Int, Ty::Bool), list(pair(Ty::Int, Ty::Bool)));
        assert_eq!(
            show_ty(&t, &mut Names::default(), 0),
            "(int -> bool) -> [(int, bool)]"
        );
    }

    #[test]
    fn letters_wrap_after_z() {
        assert_eq!(letter(25), "z");
        assert_eq!(letter(26), "a1");
    }
}
