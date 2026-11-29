//! Terms: variables, lambdas with an optional annotation, application, type abstraction and application, records
//! and projection, `if`, annotations and the primitive `inc`. Substitution of types and of terms, and a printer.

use crate::types::{Ty, show_ty, subst_ty};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum E {
    Int(i64),
    Bool(bool),
    Var(String),
    Lam(String, Option<Ty>, Box<E>),
    App(Box<E>, Box<E>),
    TLam(String, Box<E>),
    TApp(Box<E>, Ty),
    Ann(Box<E>, Ty),
    Rec(Vec<(String, E)>),
    Proj(Box<E>, String),
    If(Box<E>, Box<E>, Box<E>),
    Inc(Box<E>),
}
pub(crate) fn bx(e: E) -> Box<E> {
    Box::new(e)
}
pub(crate) fn evar(x: &str) -> E {
    E::Var(x.to_string())
}
pub(crate) fn elam(x: &str, t: Option<Ty>, b: E) -> E {
    E::Lam(x.to_string(), t, bx(b))
}
pub(crate) fn eapp(f: E, a: E) -> E {
    E::App(bx(f), bx(a))
}
/// `inc` is an ordinary annotated lambda over a primitive node, so it is a value and prints as `inc`.
pub(crate) fn prim_inc() -> E {
    elam("n", Some(Ty::Int), E::Inc(bx(evar("n"))))
}
pub(crate) fn subst_ty_e(e: &E, a: &str, s: &Ty) -> E {
    let st = |t: &Ty| subst_ty(t, a, s);
    let go = |e: &E| bx(subst_ty_e(e, a, s));
    match e {
        E::Lam(x, t, b) => E::Lam(x.clone(), t.as_ref().map(st), go(b)),
        E::App(f, x) => E::App(go(f), go(x)),
        E::TLam(x, b) => {
            if x == a {
                e.clone()
            } else {
                E::TLam(x.clone(), go(b))
            }
        }
        E::TApp(f, t) => E::TApp(go(f), st(t)),
        E::Ann(x, t) => E::Ann(go(x), st(t)),
        E::Rec(fs) => E::Rec(
            fs.iter()
                .map(|(l, x)| (l.clone(), subst_ty_e(x, a, s)))
                .collect(),
        ),
        E::Proj(x, l) => E::Proj(go(x), l.clone()),
        E::If(c, t, f) => E::If(go(c), go(t), go(f)),
        E::Inc(x) => E::Inc(go(x)),
        _ => e.clone(),
    }
}
pub(crate) fn subst_e(e: &E, x: &str, v: &E) -> E {
    let go = |e: &E| bx(subst_e(e, x, v));
    match e {
        E::Var(y) => {
            if y == x {
                v.clone()
            } else {
                e.clone()
            }
        }
        E::Lam(y, t, b) => {
            if y == x {
                e.clone()
            } else {
                E::Lam(y.clone(), t.clone(), go(b))
            }
        }
        E::App(f, a) => E::App(go(f), go(a)),
        E::TLam(a, b) => E::TLam(a.clone(), go(b)),
        E::TApp(f, t) => E::TApp(go(f), t.clone()),
        E::Ann(a, t) => E::Ann(go(a), t.clone()),
        E::Rec(fs) => E::Rec(
            fs.iter()
                .map(|(l, a)| (l.clone(), subst_e(a, x, v)))
                .collect(),
        ),
        E::Proj(a, l) => E::Proj(go(a), l.clone()),
        E::If(c, t, f) => E::If(go(c), go(t), go(f)),
        E::Inc(a) => E::Inc(go(a)),
        _ => e.clone(),
    }
}
pub(crate) fn show_e(e: &E) -> String {
    fn go(e: &E, prec: u8) -> String {
        let paren = |s: String, need: bool| if need { format!("({s})") } else { s };
        match e {
            E::Int(n) => n.to_string(),
            E::Bool(b) => b.to_string(),
            E::Var(x) => x.clone(),
            _ if *e == prim_inc() => "inc".into(),
            E::Lam(x, None, b) => paren(format!("\\{x}. {}", go(b, 0)), prec > 0),
            E::Lam(x, Some(t), b) => paren(format!("\\{x}:{}. {}", show_ty(t), go(b, 0)), prec > 0),
            E::App(f, a) => paren(format!("{} {}", go(f, 1), go(a, 2)), prec > 1),
            E::TLam(a, b) => paren(format!("/\\{a}. {}", go(b, 0)), prec > 0),
            E::TApp(f, t) => format!("{}[{}]", go(f, 2), show_ty(t)),
            E::Ann(x, t) => format!("({} : {})", go(x, 0), show_ty(t)),
            E::Rec(fs) => format!(
                "{{{}}}",
                fs.iter()
                    .map(|(l, x)| format!("{l} = {}", go(x, 0)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            E::Proj(x, l) => format!("{}.{l}", go(x, 2)),
            E::If(c, t, f) => paren(
                format!("if {} then {} else {}", go(c, 0), go(t, 0), go(f, 0)),
                prec > 0,
            ),
            E::Inc(x) => format!("<inc {}>", go(x, 2)),
        }
    }
    go(e, 0)
}
