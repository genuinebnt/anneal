//! Inference: the levels variant of Algorithm W. Bindings live in a vector (union-find style), the occurs check and
//! the level adjustment are one traversal, and `let` generalises the variables deeper than the current level.
//! `instance_of` is one-way matching, used by the checks to compare a principal type with a requested one.

use std::collections::HashMap;

use crate::parser::parse;
use crate::syntax::{Expr, K, Res, TypeError, err};
use crate::types::{Names, Scheme, Ty, fun, list, pair, show_ty};

enum UErr {
    Mismatch(Ty, Ty),
    Occurs(Ty, Ty),
}

pub(crate) struct Infer {
    binding: Vec<Option<Ty>>, // type variable -> its solution
    level: Vec<usize>,        // type variable -> let-nesting level
    cur: usize,
    env: Vec<(String, Scheme)>,
    pub(crate) unifications: usize,
}

impl Infer {
    pub(crate) fn new() -> Self {
        let (a, b) = (Ty::Gen(0), Ty::Gen(1));
        let ints = |r: Ty| fun(Ty::Int, fun(Ty::Int, r));
        let prims = vec![
            ("fst", 2, fun(pair(a.clone(), b.clone()), a.clone())),
            ("snd", 2, fun(pair(a.clone(), b.clone()), b.clone())),
            (
                "uncons",
                2,
                fun(
                    list(a.clone()),
                    fun(
                        b.clone(),
                        fun(fun(a.clone(), fun(list(a.clone()), b.clone())), b.clone()),
                    ),
                ),
            ),
            ("not", 0, fun(Ty::Bool, Ty::Bool)),
            ("+", 0, ints(Ty::Int)),
            ("-", 0, ints(Ty::Int)),
            ("*", 0, ints(Ty::Int)),
            ("<", 0, ints(Ty::Bool)),
            ("==", 0, ints(Ty::Bool)),
            ("::", 1, fun(a.clone(), fun(list(a.clone()), list(a)))),
        ];
        let env = prims
            .into_iter()
            .map(|(n, k, ty)| (n.to_string(), Scheme { n: k, ty }))
            .collect();
        Infer {
            binding: vec![],
            level: vec![],
            cur: 0,
            env,
            unifications: 0,
        }
    }
    fn fresh(&mut self) -> Ty {
        self.binding.push(None);
        self.level.push(self.cur);
        Ty::Var(self.binding.len() - 1)
    }
    fn prune(&self, t: &Ty) -> Ty {
        let mut t = t.clone();
        while let Ty::Var(v) = t {
            match &self.binding[v] {
                Some(n) => t = n.clone(),
                None => break,
            }
        }
        t
    }
    fn zonk(&self, t: &Ty) -> Ty {
        match self.prune(t) {
            Ty::Fun(a, b) => fun(self.zonk(&a), self.zonk(&b)),
            Ty::Pair(a, b) => pair(self.zonk(&a), self.zonk(&b)),
            Ty::List(a) => list(self.zonk(&a)),
            other => other,
        }
    }
    /// The occurs check and the level adjustment are one traversal: lower every variable inside `t` to `lvl`.
    fn occurs_adjust(&mut self, x: usize, lvl: usize, t: &Ty) -> bool {
        match self.prune(t) {
            Ty::Var(y) if y == x => true,
            Ty::Var(y) => {
                self.level[y] = self.level[y].min(lvl);
                false
            }
            Ty::Fun(a, b) | Ty::Pair(a, b) => {
                self.occurs_adjust(x, lvl, &a) || self.occurs_adjust(x, lvl, &b)
            }
            Ty::List(a) => self.occurs_adjust(x, lvl, &a),
            _ => false,
        }
    }
    fn unify(&mut self, a: &Ty, b: &Ty) -> Result<(), UErr> {
        self.unifications += 1;
        let (a, b) = (self.prune(a), self.prune(b));
        match (&a, &b) {
            (Ty::Var(x), Ty::Var(y)) if x == y => Ok(()),
            (Ty::Var(x), _) | (_, Ty::Var(x)) => {
                let other = if matches!(a, Ty::Var(_)) { &b } else { &a };
                if self.occurs_adjust(*x, self.level[*x], other) {
                    return Err(UErr::Occurs(Ty::Var(*x), self.zonk(other)));
                }
                self.binding[*x] = Some(other.clone());
                Ok(())
            }
            (Ty::Int, Ty::Int) | (Ty::Bool, Ty::Bool) => Ok(()),
            (Ty::Rigid(i), Ty::Rigid(j)) if i == j => Ok(()),
            (Ty::Fun(a1, r1), Ty::Fun(a2, r2)) | (Ty::Pair(a1, r1), Ty::Pair(a2, r2)) => {
                self.unify(a1, a2)?;
                self.unify(r1, r2)
            }
            (Ty::List(x), Ty::List(y)) => self.unify(x, y),
            _ => Err(UErr::Mismatch(self.zonk(&a), self.zonk(&b))),
        }
    }
    /// Unify and turn a failure into a message that names the conflicting types.
    fn expect_eq(
        &mut self,
        expected: &Ty,
        found: &Ty,
        what: &str,
        lo: usize,
        hi: usize,
    ) -> Res<()> {
        let Err(ue) = self.unify(expected, found) else {
            return Ok(());
        };
        let (e, f) = (self.zonk(expected), self.zonk(found));
        let mut n = Names::default();
        let head = format!(
            "{what}: expected `{}`, found `{}`",
            show_ty(&e, &mut n, 0),
            show_ty(&f, &mut n, 0)
        );
        let msg = match ue {
            UErr::Mismatch(x, y)
                if (x.clone(), y.clone()) != (e.clone(), f.clone())
                    && (y.clone(), x.clone()) != (e, f) =>
            {
                format!(
                    "{head} (cannot unify `{}` with `{}`)",
                    show_ty(&x, &mut n, 0),
                    show_ty(&y, &mut n, 0)
                )
            }
            UErr::Mismatch(..) => head,
            UErr::Occurs(v, t) => {
                format!(
                    "{what}: infinite type, `{}` occurs in `{}` (occurs check)",
                    show_ty(&v, &mut n, 0),
                    show_ty(&t, &mut n, 0)
                )
            }
        };
        err(msg, lo, hi)
    }
    /// Variables deeper than the current level are not reachable from the environment: quantify them.
    fn generalise(&self, t: &Ty) -> Scheme {
        fn go(i: &Infer, t: &Ty, map: &mut HashMap<usize, usize>) -> Ty {
            match i.prune(t) {
                Ty::Var(v) if i.level[v] > i.cur => {
                    let n = map.len();
                    Ty::Gen(*map.entry(v).or_insert(n))
                }
                Ty::Fun(a, b) => fun(go(i, &a, map), go(i, &b, map)),
                Ty::Pair(a, b) => pair(go(i, &a, map), go(i, &b, map)),
                Ty::List(a) => list(go(i, &a, map)),
                other => other,
            }
        }
        let mut map = HashMap::new();
        let ty = go(self, t, &mut map);
        Scheme { n: map.len(), ty }
    }
    fn instantiate(&mut self, s: &Scheme) -> Ty {
        let vars: Vec<Ty> = (0..s.n).map(|_| self.fresh()).collect();
        fn go(t: &Ty, vars: &[Ty]) -> Ty {
            match t {
                Ty::Gen(i) => vars[*i].clone(),
                Ty::Fun(a, b) => fun(go(a, vars), go(b, vars)),
                Ty::Pair(a, b) => pair(go(a, vars), go(b, vars)),
                Ty::List(a) => list(go(a, vars)),
                other => other.clone(),
            }
        }
        go(&s.ty, &vars)
    }
    fn with_binding<T>(
        &mut self,
        name: &str,
        s: Scheme,
        f: impl FnOnce(&mut Self) -> Res<T>,
    ) -> Res<T> {
        self.env.push((name.to_string(), s));
        let r = f(self);
        self.env.pop();
        r
    }
    pub(crate) fn infer(&mut self, e: &Expr) -> Res<Ty> {
        match &e.k {
            K::Int(_) => Ok(Ty::Int),
            K::Bool(_) => Ok(Ty::Bool),
            K::Nil => Ok(list(self.fresh())),
            K::Var(x) => match self
                .env
                .iter()
                .rev()
                .find(|(n, _)| n == x)
                .map(|(_, s)| s.clone())
            {
                Some(s) => Ok(self.instantiate(&s)),
                None => err(format!("unbound variable `{x}`"), e.lo, e.hi),
            },
            K::Lam(x, body) => {
                let a = self.fresh();
                let r = self.with_binding(
                    x,
                    Scheme {
                        n: 0,
                        ty: a.clone(),
                    },
                    |s| s.infer(body),
                )?;
                Ok(fun(a, r))
            }
            K::App(f, arg) => {
                let tf = self.infer(f)?;
                let ta = self.infer(arg)?;
                match self.prune(&tf) {
                    // Known function type: blame the ARGUMENT precisely.
                    Ty::Fun(p, r) => {
                        self.expect_eq(&p, &ta, "argument type mismatch", arg.lo, arg.hi)?;
                        Ok(*r)
                    }
                    other => {
                        let r = self.fresh();
                        self.expect_eq(&other, &fun(ta, r.clone()), "in application", e.lo, e.hi)?;
                        Ok(r)
                    }
                }
            }
            K::Let(x, rhs, body) => {
                self.cur += 1;
                let t = self.infer(rhs);
                self.cur -= 1;
                let scheme = self.generalise(&t?);
                self.with_binding(x, scheme, |s| s.infer(body))
            }
            K::LetRec(x, rhs, body) => {
                if !matches!(rhs.k, K::Lam(..)) {
                    return err(
                        "the right-hand side of `let rec` must be a function",
                        rhs.lo,
                        rhs.hi,
                    );
                }
                self.cur += 1;
                let tv = self.fresh(); // monomorphic inside its own definition, polymorphic afterwards
                let t = self.with_binding(
                    x,
                    Scheme {
                        n: 0,
                        ty: tv.clone(),
                    },
                    |s| s.infer(rhs),
                );
                let unified = t.and_then(|t| {
                    self.expect_eq(&tv, &t, "recursive definition", rhs.lo, rhs.hi)
                        .map(|_| t)
                });
                self.cur -= 1;
                let scheme = self.generalise(&unified?);
                self.with_binding(x, scheme, |s| s.infer(body))
            }
            K::If(c, t, f) => {
                let tc = self.infer(c)?;
                self.expect_eq(&Ty::Bool, &tc, "`if` condition", c.lo, c.hi)?;
                let tt = self.infer(t)?;
                let tf = self.infer(f)?;
                self.expect_eq(
                    &tt,
                    &tf,
                    "`else` branch must match the `then` branch",
                    f.lo,
                    f.hi,
                )?;
                Ok(tt)
            }
            K::Pair(a, b) => Ok(pair(self.infer(a)?, self.infer(b)?)),
        }
    }
}

/// Infers the principal type scheme of a closed program given as source text.
pub(crate) fn principal(source: &str) -> Res<Scheme> {
    let e = parse(source)?;
    let mut inf = Infer::new();
    inf.cur = 1; // like a top-level `let`: whatever stays free is generalised
    let t = inf.infer(&e)?;
    inf.cur = 0;
    Ok(inf.generalise(&t))
}

pub(crate) fn render_error(source: &str, e: &TypeError) -> String {
    let hi = e.hi.max(e.lo + 1);
    format!(
        "error: {}\n   | {source}\n   | {}{}",
        e.msg,
        " ".repeat(e.lo),
        "^".repeat(hi - e.lo)
    )
}

/// One-way matching: is `specific` an instance of `general` (whose Gen variables may be bound consistently)?
pub(crate) fn instance_of(general: &Ty, specific: &Ty, bind: &mut Vec<Option<Ty>>) -> bool {
    match (general, specific) {
        (Ty::Gen(i), t) => {
            if bind.len() <= *i {
                bind.resize(*i + 1, None);
            }
            match &bind[*i] {
                Some(b) => b == t,
                None => {
                    bind[*i] = Some(t.clone());
                    true
                }
            }
        }
        (Ty::Fun(a, b), Ty::Fun(c, d)) | (Ty::Pair(a, b), Ty::Pair(c, d)) => {
            instance_of(a, c, bind) && instance_of(b, d, bind)
        }
        (Ty::List(a), Ty::List(b)) => instance_of(a, b, bind),
        (x, y) => x == y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::show_scheme;

    fn ty(src: &str) -> String {
        show_scheme(&principal(src).unwrap_or_else(|e| panic!("{src}: {}", e.msg)))
    }

    #[test]
    fn let_generalises_but_a_lambda_parameter_does_not() {
        assert_eq!(ty("let id = \\x. x in (id 1, id true)"), "(int, bool)");
        assert!(principal("(\\id. (id 1, id true)) (\\x. x)").is_err());
    }

    #[test]
    fn a_variable_from_the_environment_stays_monomorphic_under_let() {
        // y is bound by the outer lambda, so f's type mentions it and it must not be generalised.
        assert_eq!(
            ty("\\y. let f = \\x. y in (f 1, f true)"),
            "forall a. a -> (a, a)"
        );
    }

    #[test]
    fn the_occurs_check_rejects_self_application() {
        let e = principal("\\x. x x").unwrap_err();
        assert!(e.msg.contains("occurs check"), "{}", e.msg);
    }

    #[test]
    fn an_instance_binds_each_quantified_variable_once() {
        let general = fun(Ty::Gen(0), Ty::Gen(0));
        assert!(instance_of(&general, &fun(Ty::Int, Ty::Int), &mut vec![]));
        assert!(!instance_of(&general, &fun(Ty::Int, Ty::Bool), &mut vec![]));
    }

    #[test]
    fn errors_render_a_caret_under_the_span() {
        let src = "1 + true";
        let e = principal(src).unwrap_err();
        assert_eq!(render_error(src, &e).lines().last(), Some("   |     ^^^^"));
    }
}
