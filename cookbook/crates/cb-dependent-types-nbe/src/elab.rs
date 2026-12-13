//! Bidirectional elaboration: `check` takes the expected type, `infer` returns one. A `Program` is a growing context
//! of definitions, each checked against its declared type, whose values stay visible to later ones.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::core::{PRIM_TYPES, R, Tm, app_tm, nat_lit, show_tm};
use crate::nbe::{Head, Val, eval, force, new_meta, quote, var};
use crate::parser::{S, parse};
use crate::unify::{unify, zonk};
thread_local! {
    static PRIM_TY_CACHE: RefCell<HashMap<&'static str, Val>> = RefCell::new(HashMap::new());
}

#[derive(Clone)]
pub(crate) struct Cx {
    env: Vec<Val>,
    tys: Vec<Val>,
    names: Vec<String>,
}

impl Cx {
    fn empty() -> Cx {
        Cx {
            env: vec![],
            tys: vec![],
            names: vec![],
        }
    }
    fn lvl(&self) -> usize {
        self.env.len()
    }
    fn bind(&self, name: &str, ty: Val) -> Cx {
        let mut c = self.clone();
        c.env.push(var(self.lvl()));
        c.tys.push(ty);
        c.names.push(name.to_string());
        c
    }
    /// a `let`/definition: the variable's VALUE is known, so the body may compute with it
    fn define(&self, name: &str, ty: Val, val: Val) -> Cx {
        let mut c = self.clone();
        c.env.push(val);
        c.tys.push(ty);
        c.names.push(name.to_string());
        c
    }
    fn show(&self, v: &Val) -> String {
        show_tm(&mut self.names.clone(), &quote(self.lvl(), v), 0)
    }
    fn context(&self) -> String {
        if self.names.is_empty() {
            return "(empty)".into();
        }
        self.names
            .iter()
            .zip(&self.tys)
            .map(|(n, t)| {
                format!(
                    "{n} : {}",
                    show_tm(&mut self.names.clone(), &quote(self.lvl(), t), 0)
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}
fn prim_type(p: &'static str) -> Val {
    if let Some(v) = PRIM_TY_CACHE.with(|c| c.borrow().get(p).cloned()) {
        return v;
    }
    let src = PRIM_TYPES.iter().find(|(n, _)| *n == p).unwrap().1;
    let s = parse(src).expect("primitive type parses");
    let tm = check_ty(&Cx::empty(), &s)
        .unwrap_or_else(|e| panic!("primitive type of {p} is ill-formed: {e}"));
    let v = eval(&[], &tm);
    PRIM_TY_CACHE.with(|c| c.borrow_mut().insert(p, v.clone()));
    v
}
fn check_ty(cx: &Cx, s: &S) -> R<Tm> {
    check(cx, s, &Val::Ty)
}
fn check(cx: &Cx, s: &S, ty: &Val) -> R<Tm> {
    let ty = force(ty);
    match (s, &ty) {
        (S::Lam(x, b), Val::Pi(_, dom, clo)) => {
            let body_ty = clo.apply(var(cx.lvl()));
            let b2 = check(&cx.bind(x, (**dom).clone()), b, &body_ty)?;
            Ok(Tm::Lam(x.clone(), Rc::new(b2)))
        }
        (S::Let(x, t, d, b), _) => {
            let t2 = check_ty(cx, t)?;
            let tv = eval(&cx.env, &t2);
            let d2 = check(cx, d, &tv)?;
            let dv = eval(&cx.env, &d2);
            let b2 = check(&cx.define(x, tv, dv), b, &ty)?;
            Ok(Tm::Let(x.clone(), Box::new(d2), Rc::new(b2)))
        }
        (S::Hole, _) => Ok(Tm::Meta(new_meta(cx.lvl()))),
        (S::Named(h), _) => Err(format!(
            "hole ?{h} : {}\n    in context: {}",
            cx.show(&ty),
            cx.context()
        )),
        _ => {
            let (t, got) = infer(cx, s)?;
            unify(cx.lvl(), &got, &ty).map_err(|e| {
                format!(
                    "type mismatch: expected `{}` but the term has type `{}` ({e})",
                    cx.show(&ty),
                    cx.show(&got)
                )
            })?;
            Ok(t)
        }
    }
}
fn infer(cx: &Cx, s: &S) -> R<(Tm, Val)> {
    match s {
        S::Var(x) => {
            if let Some(pos) = cx.names.iter().rposition(|n| n == x) {
                return Ok((Tm::V(cx.lvl() - 1 - pos), cx.tys[pos].clone()));
            }
            match PRIM_TYPES.iter().find(|(n, _)| n == x) {
                Some((p, _)) => Ok((Tm::Prim(p), prim_type(p))),
                None => Err(format!("unbound variable `{x}`")),
            }
        }
        S::Ty => Ok((Tm::Ty, Val::Ty)),
        S::Num(n) => Ok((nat_lit(*n), Val::Prim("Nat", vec![]))),
        S::Pi(x, a, b) => {
            let a2 = check_ty(cx, a)?;
            let av = eval(&cx.env, &a2);
            let b2 = check_ty(&cx.bind(x, av), b)?;
            Ok((Tm::Pi(x.clone(), Box::new(a2), Rc::new(b2)), Val::Ty))
        }
        S::App(f, a) => {
            let (ft, fty) = infer(cx, f)?;
            match force(&fty) {
                Val::Pi(_, dom, clo) => {
                    let at = check(cx, a, &dom)?;
                    let av = eval(&cx.env, &at);
                    Ok((app_tm(ft, at), clo.apply(av)))
                }
                other => Err(format!(
                    "expected a function but this has type `{}`",
                    cx.show(&other)
                )),
            }
        }
        S::Ann(e, t) => {
            let t2 = check_ty(cx, t)?;
            let tv = eval(&cx.env, &t2);
            let e2 = check(cx, e, &tv)?;
            Ok((e2, tv))
        }
        S::Let(x, t, d, b) => {
            let t2 = check_ty(cx, t)?;
            let tv = eval(&cx.env, &t2);
            let d2 = check(cx, d, &tv)?;
            let dv = eval(&cx.env, &d2);
            let (b2, bty) = infer(&cx.define(x, tv, dv), b)?;
            // `bty` may be used outside the `let` as it is: it is a VALUE, and `define` already put the let variable's value into it
            Ok((Tm::Let(x.clone(), Box::new(d2), Rc::new(b2)), bty))
        }
        S::Hole => {
            let a = new_meta(cx.lvl());
            let t = new_meta(cx.lvl());
            Ok((Tm::Meta(t), Val::Neu(Head::Meta(a), vec![])))
        }
        S::Lam(..) => Err(
            "cannot infer the type of a lambda; add an annotation like `(\\x. e : A -> B)`".into(),
        ),
        S::Named(h) => Err(format!("hole ?{h}: its type is unknown here; annotate it")),
    }
}

/// A growing global context of definitions. Each definition is checked against its declared type; its VALUE stays visible, so later
/// definitions (and types!) compute through it.
pub(crate) struct Program {
    pub(crate) top: Cx,
}

impl Program {
    pub(crate) fn new() -> Self {
        Program { top: Cx::empty() }
    }
    pub(crate) fn define(&mut self, name: &str, ty_src: &str, tm_src: &str) -> R<()> {
        let ty = zonk(self.top.lvl(), &check_ty(&self.top, &parse(ty_src)?)?)?;
        let tv = eval(&self.top.env, &ty);
        let tm = zonk(self.top.lvl(), &check(&self.top, &parse(tm_src)?, &tv)?)?;
        let val = eval(&self.top.env, &tm);
        self.top = self.top.define(name, tv, val);
        Ok(())
    }
    pub(crate) fn normalise(&self, src: &str) -> R<(String, String)> {
        let (tm, ty) = infer(&self.top, &parse(src)?)?;
        let tm = zonk(self.top.lvl(), &tm)?;
        let nf = quote(self.top.lvl(), &eval(&self.top.env, &tm));
        Ok((
            show_tm(&mut self.top.names.clone(), &nf, 0),
            self.top.show(&ty),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_definition_computes_inside_later_types() {
        let mut p = Program::new();
        p.define("two", "Nat", "2").unwrap();
        p.define("v", "Vec Nat two", "cons Nat _ 1 (cons Nat _ 2 (nil Nat))")
            .unwrap();
        assert_eq!(p.normalise("v").unwrap().1, "Vec Nat 2");
    }

    #[test]
    fn checking_mode_lets_a_lambda_omit_its_annotation() {
        let mut p = Program::new();
        assert!(p.define("id", "Nat -> Nat", r"\x. x").is_ok());
        let e = p.normalise(r"\x. x").unwrap_err();
        assert!(e.contains("cannot infer the type of a lambda"), "{e}");
    }

    #[test]
    fn a_typed_hole_reports_its_goal_and_context() {
        let mut p = Program::new();
        let e = p
            .define("f", "(n : Nat) -> Vec Nat n", r"\n. ?body")
            .unwrap_err();
        assert!(e.starts_with("hole ?body : Vec Nat n"), "{e}");
        assert!(e.contains("in context: n : Nat"), "{e}");
    }
}
