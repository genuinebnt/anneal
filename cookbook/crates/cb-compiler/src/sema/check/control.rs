//! Control flow and operators: `break`, `if`, `match`, unary and binary operators.
//!
//! `if` and `match` find the common type of their branches with `join`, which skips `!` branches,
//! so `if c { return 1 } else { 2 }` has type `int`.

use super::{Checker, Why};
use crate::diag::Diagnostic;
use crate::sema::hir::*;
use crate::sema::types::*;
use crate::syntax::ast::{self, BinOp, Expr, UnOp};

impl Checker<'_> {
    pub(super) fn needs_annotation(&mut self, e: &Expr, what: &str) -> HirExpr {
        self.diags.push(
            Diagnostic::error("E0310", "type annotations needed")
                .primary(e.span, format!("the type must be known before {what}"))
                .help("add a type annotation to the variable"),
        );
        self.err_expr(e)
    }

    pub(super) fn outside_loop(&mut self, e: &Expr, kw: &str) {
        self.diags.push(
            Diagnostic::error("E0214", format!("`{kw}` outside of a loop"))
                .primary(e.span, format!("cannot `{kw}` here"))
                .note("`break` and `continue` only work inside `while` and `loop`"),
        );
    }

    pub(super) fn check_break(&mut self, e: &Expr, v: Option<&Expr>) -> HirExpr {
        let hv = v.map(|x| self.check_expr(x));
        if self.loops.is_empty() {
            self.outside_loop(e, "break");
        } else {
            let i = self.loops.len() - 1;
            if !self.loops[i].is_loop {
                if let Some(h) = &hv {
                    self.diags.push(
                        Diagnostic::error("E0219", "`break` with value from a `while` loop")
                            .primary(h.span, "can only break with a value inside `loop`")
                            .help("use `loop` if you need a value"),
                    );
                }
            } else {
                let vty = hv.as_ref().map(|h| h.ty.clone()).unwrap_or(Ty::Unit);
                self.loops[i].has_break = true;
                match self.loops[i].break_ty.clone() {
                    None => self.loops[i].break_ty = Some(vty),
                    Some(bt) => {
                        let span = hv.as_ref().map(|h| h.span).unwrap_or(e.span);
                        self.demand(
                            span,
                            &bt,
                            &vty,
                            Why::msg("`break` values must all have the same type"),
                        );
                    }
                }
            }
        }
        self.mk(e, Ty::Never, HirExprKind::Break(hv.map(Box::new)))
    }

    pub(super) fn check_if(
        &mut self,
        e: &Expr,
        cond: &Expr,
        then: &ast::Block,
        els: Option<&Expr>,
    ) -> HirExpr {
        let c = self.check_expr(cond);
        self.demand(
            c.span,
            &Ty::Bool,
            &c.ty.clone(),
            Why::msg("`if` condition must be `bool`"),
        );
        let t = self.check_block(then);
        let t = HirExpr { id: then.id, ..t };
        match els {
            Some(el) => {
                let h = self.check_expr(el);
                let ty = self.join(&t, &h, "`if` and `else` have incompatible types");
                self.mk(
                    e,
                    ty,
                    HirExprKind::If(Box::new(c), Box::new(t), Some(Box::new(h))),
                )
            }
            None => {
                self.demand(
                    then.span,
                    &Ty::Unit,
                    &t.ty.clone(),
                    Why {
                        msg: Some("`if` may be missing an `else` clause"),
                        help: Some(
                            "an `if` without `else` must have type `()`; add an `else` branch"
                                .into(),
                        ),
                        origin: None,
                    },
                );
                self.mk(e, Ty::Unit, HirExprKind::If(Box::new(c), Box::new(t), None))
            }
        }
    }

    pub(super) fn check_match(
        &mut self,
        e: &Expr,
        scrut: &Expr,
        arms: &[ast::MatchArm],
    ) -> HirExpr {
        let s = self.check_expr(scrut);
        let mut harms: Vec<HirArm> = Vec::new();
        let mut result: Option<HirExpr> = None;
        for arm in arms {
            self.push_scope(arm.span.end);
            let mut binds = Vec::new();
            let pat = self.check_pat(&arm.pat, &s.ty.clone(), &mut binds, None);
            for (_, def, _) in &binds {
                self.scope_insert(*def, arm.pat.span.end);
            }
            let guard = arm.guard.as_ref().map(|g| {
                let h = self.check_expr(g);
                self.demand(
                    h.span,
                    &Ty::Bool,
                    &h.ty.clone(),
                    Why::msg("match guards must be `bool`"),
                );
                h
            });
            let body = self.check_expr(&arm.body);
            self.pop_scope();
            match &result {
                None => {
                    result = Some(HirExpr {
                        id: body.id,
                        span: body.span,
                        ty: body.ty.clone(),
                        kind: HirExprKind::Error,
                    })
                }
                Some(prev) => {
                    let prev = prev.clone();
                    let ty = self.join(&prev, &body, "`match` arms have incompatible types");
                    result = Some(HirExpr { ty, ..prev });
                }
            }
            harms.push(HirArm {
                id: arm.id,
                span: arm.span,
                pat,
                guard,
                body,
            });
        }
        let ty = result.map(|r| r.ty).unwrap_or(Ty::Never);
        self.mk(e, ty, HirExprKind::Match(Box::new(s), harms))
    }

    pub(super) fn check_unary(&mut self, e: &Expr, op: UnOp, a: &Expr) -> HirExpr {
        let h = self.check_expr(a);
        let want = if op == UnOp::Neg { Ty::Int } else { Ty::Bool };
        let t = self.shallow(&h.ty);
        let ty = match t {
            Ty::Error => Ty::Error,
            Ty::Never => want.clone(),
            Ty::Var(_) => {
                self.infer.unify(&t, &want).ok();
                want.clone()
            }
            ref t if *t == want => want.clone(),
            t => {
                let t = self.infer.zonk(&t);
                let sym = if op == UnOp::Neg { "-" } else { "!" };
                self.diags.push(
                    Diagnostic::error(
                        "E0305",
                        format!("cannot apply unary operator `{sym}` to type `{t}`"),
                    )
                    .primary(e.span, format!("`{sym}` needs `{want}`")),
                );
                Ty::Error
            }
        };
        self.mk(e, ty, HirExprKind::Unary(op, Box::new(h)))
    }

    /// Type of `l op r`, reporting E0304/E0301 when the operands do not fit.
    pub(super) fn binary_ty(&mut self, e: &Expr, op: BinOp, l: &HirExpr, r: &HirExpr) -> Ty {
        let fallback = if op.is_comparison() || matches!(op, BinOp::And | BinOp::Or) {
            Ty::Bool
        } else {
            Ty::Error
        };
        let (mut lt, mut rt) = (self.shallow(&l.ty), self.shallow(&r.ty));
        if lt.is_error() || rt.is_error() {
            return fallback;
        }
        match (&lt, &rt) {
            (Ty::Never, Ty::Never) => return fallback,
            (Ty::Never, _) => lt = rt.clone(),
            (_, Ty::Never) => rt = lt.clone(),
            _ => {}
        }
        match (&lt, &rt) {
            (Ty::Var(_), Ty::Var(_)) => {
                self.diags.push(
                    Diagnostic::error("E0310", "type annotations needed")
                        .primary(e.span, "cannot infer the operand types"),
                );
                return fallback;
            }
            (Ty::Var(_), t) => {
                self.infer.unify(&lt, t).ok();
                lt = t.clone();
            }
            (t, Ty::Var(_)) => {
                self.infer.unify(&rt, t).ok();
                rt = t.clone();
            }
            _ => {}
        }
        let (lt, rt) = (self.infer.zonk(&lt), self.infer.zonk(&rt));
        let bad = |this: &mut Self, note: Option<&str>| {
            let mut d = Diagnostic::error(
                "E0304",
                format!("cannot apply `{}` to `{lt}` and `{rt}`", op.symbol()),
            )
            .primary(
                e.span,
                format!("no `{}` for `{lt}` and `{rt}`", op.symbol()),
            );
            if let Some(n) = note {
                d = d.help(n);
            }
            if lt == Ty::Str && matches!(rt, Ty::Int | Ty::Bool) && op == BinOp::Add {
                d = d.help("convert the right side with `to_str(..)` before concatenating");
            }
            this.diags.push(d);
            fallback.clone()
        };
        match op {
            BinOp::Add if lt == Ty::Int && rt == Ty::Int => Ty::Int,
            BinOp::Add if lt == Ty::Str && rt == Ty::Str => Ty::Str,
            BinOp::Add => bad(self, Some("`+` works on two `int`s or two `str`s")),
            BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                if lt == Ty::Int && rt == Ty::Int {
                    Ty::Int
                } else {
                    bad(self, Some("arithmetic works on `int`s"))
                }
            }
            BinOp::And | BinOp::Or => {
                if lt == Ty::Bool && rt == Ty::Bool {
                    Ty::Bool
                } else {
                    bad(self, Some("logical operators need `bool`s"))
                }
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                if lt == rt && matches!(lt, Ty::Int | Ty::Str) {
                    Ty::Bool
                } else {
                    bad(self, Some("ordering works on two `int`s or two `str`s"))
                }
            }
            BinOp::Eq | BinOp::Ne => {
                if lt.has_fn() || rt.has_fn() {
                    return bad(self, Some("function values cannot be compared"));
                }
                self.demand(
                    r.span,
                    &l.ty.clone(),
                    &r.ty.clone(),
                    Why::origin(l.span, &format!("this is of type `{lt}`")),
                );
                Ty::Bool
            }
        }
    }
}
