//! Unification helpers: thin wrappers over [`Infer`](crate::sema::unify::Infer).
//!
//! `demand` is the one place a type mismatch is reported. It accepts `!` anywhere (coercion, not
//! unification), and stays quiet when either side is already `Error`, so one mistake reports once.

use super::{Checker, Why};
use crate::diag::Diagnostic;
use crate::sema::hir::*;
use crate::sema::types::*;
use crate::sema::unify::UnifyError;
use crate::source::Span;
use crate::syntax::ast::Expr;

impl Checker<'_> {
    pub(in crate::sema) fn fresh(&mut self) -> Ty {
        self.infer.fresh()
    }

    pub(in crate::sema) fn shallow(&self, t: &Ty) -> Ty {
        self.infer.shallow(t)
    }

    /// Require `found` to be usable where `expected` is needed. `!` is accepted anywhere.
    pub(in crate::sema) fn demand(
        &mut self,
        span: Span,
        expected: &Ty,
        found: &Ty,
        why: Why,
    ) -> bool {
        if self.shallow(found) == Ty::Never {
            return true;
        }
        match self.infer.unify(expected, found) {
            Ok(()) => true,
            Err(UnifyError::Mismatch(..)) => {
                let (e, f) = (self.infer.zonk(expected), self.infer.zonk(found));
                if e.has_error() || f.has_error() {
                    return false;
                }
                let mut d = Diagnostic::error("E0301", why.msg.unwrap_or("mismatched types"))
                    .primary(span, format!("expected `{e}`, found `{f}`"));
                if let Some((s, t)) = why.origin {
                    d = d.secondary(s, t);
                }
                match (&e, &f) {
                    (Ty::Str, Ty::Int | Ty::Bool) => d = d.help("convert with `to_str(..)`"),
                    (Ty::Int, Ty::Bool) => d = d.help("convert with `x as int`"),
                    (Ty::Bool, Ty::Int) => d = d.help("compare with `!= 0` to get a `bool`"),
                    _ => {}
                }
                if let Some(h) = why.help {
                    d = d.help(h);
                }
                self.diags.push(d);
                false
            }
            Err(UnifyError::Occurs(_, t)) => {
                self.diags.push(
                    Diagnostic::error("E0311", "cannot construct an infinite type").primary(
                        span,
                        format!("this would make a type that contains itself (`{t}`)"),
                    ),
                );
                false
            }
        }
    }

    /// The common type of two branches (`!` branches do not constrain).
    pub(super) fn join(&mut self, a: &HirExpr, b: &HirExpr, msg: &'static str) -> Ty {
        let (ta, tb) = (self.shallow(&a.ty), self.shallow(&b.ty));
        if ta == Ty::Never {
            return b.ty.clone();
        }
        if tb == Ty::Never {
            return a.ty.clone();
        }
        let why = Why {
            msg: Some(msg),
            origin: Some((
                a.span,
                format!("this is of type `{}`", self.infer.zonk(&a.ty)),
            )),
            help: None,
        };
        self.demand(b.span, &a.ty, &b.ty, why);
        a.ty.clone()
    }

    pub(super) fn mk(&self, e: &Expr, ty: Ty, kind: HirExprKind) -> HirExpr {
        HirExpr {
            id: e.id,
            span: e.span,
            ty,
            kind,
        }
    }

    pub(super) fn err_expr(&self, e: &Expr) -> HirExpr {
        self.mk(e, Ty::Error, HirExprKind::Error)
    }

    pub(in crate::sema) fn fresh_args(&mut self, generics: &[Name]) -> Vec<Ty> {
        generics.iter().map(|_| self.fresh()).collect()
    }

    pub(super) fn note_use(&mut self, def: DefId) {
        if let Some(cur) = self.cur_item {
            self.uses.entry(cur).or_default().push(def);
        }
    }
}
