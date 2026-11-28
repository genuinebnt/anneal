//! Blocks and statements: `check_block` opens a scope, checks each statement, and gives the
//! block the type of its tail expression. `let` checks the pattern against the initialiser and an
//! optional annotation.

use super::{Checker, Why, peel};
use crate::diag::Diagnostic;
use crate::sema::hir::*;
use crate::sema::types::*;
use crate::source::Span;
use crate::syntax::ast::{self, Expr, ExprKind, StmtKind};

impl Checker<'_> {
    pub(super) fn check_block(&mut self, b: &ast::Block) -> HirExpr {
        self.push_scope(b.span.end);
        let mut stmts = Vec::new();
        let mut diverged: Option<Span> = None;
        let mut warned = false;
        for s in &b.stmts {
            if let (Some(dspan), false) = (diverged, warned)
                && !matches!(s.kind, StmtKind::Error)
            {
                warned = true;
                self.diags.push(
                    Diagnostic::warning("W0503", "unreachable statement")
                        .primary(s.span, "unreachable statement")
                        .secondary(dspan, "any code following this expression is unreachable"),
                );
            }
            match &s.kind {
                StmtKind::Error => {}
                StmtKind::Let { pat, ty, init } => {
                    stmts.push(self.check_let(s, pat, ty.as_ref(), init.as_ref()))
                }
                StmtKind::Expr { expr, semi } => {
                    let h = self.check_expr(expr);
                    if !semi {
                        self.demand(
                            expr.span,
                            &Ty::Unit,
                            &h.ty.clone(),
                            Why::msg("expected `()`, but this block-like expression has a value"),
                        );
                    } else {
                        self.warn_unused_value(expr, &h);
                    }
                    if self.shallow(&h.ty) == Ty::Never && diverged.is_none() {
                        diverged = Some(expr.span);
                    }
                    stmts.push(HirStmt::Expr(h));
                }
            }
        }
        let mut tail = None;
        let mut ty = Ty::Unit;
        if let Some(t) = &b.tail {
            if let (Some(dspan), false) = (diverged, warned) {
                self.diags.push(
                    Diagnostic::warning("W0503", "unreachable expression")
                        .primary(t.span, "unreachable expression")
                        .secondary(dspan, "any code following this expression is unreachable"),
                );
            }
            let h = self.check_expr(t);
            ty = h.ty.clone();
            tail = Some(Box::new(h));
        }
        if diverged.is_some() {
            ty = Ty::Never;
        }
        self.pop_scope();
        HirExpr {
            id: b.id,
            span: b.span,
            ty,
            kind: HirExprKind::Block(HirBlock { stmts, tail }),
        }
    }

    fn warn_unused_value(&mut self, e: &Expr, h: &HirExpr) {
        let inner = peel(e);
        let pure = matches!(
            inner.kind,
            ExprKind::Lit(_)
                | ExprKind::Path(_)
                | ExprKind::Unary(..)
                | ExprKind::Binary(..)
                | ExprKind::Field(..)
                | ExprKind::TupleField(..)
                | ExprKind::Index(..)
                | ExprKind::Tuple(_)
                | ExprKind::Array(_)
                | ExprKind::Cast(..)
                | ExprKind::Struct { .. }
        );
        if pure && !h.ty.is_error() && h.ty != Ty::Never {
            self.diags.push(
                Diagnostic::warning("W0509", "unused value that is never used")
                    .primary(e.span, "this value is computed and then discarded"),
            );
        }
    }

    fn check_let(
        &mut self,
        s: &ast::Stmt,
        pat: &ast::Pattern,
        ann: Option<&ast::Type>,
        init: Option<&Expr>,
    ) -> HirStmt {
        let ann_ty = ann.map(|t| {
            let g = self.generics.clone();
            (self.lower_type(t, &g), t.span)
        });
        let init_h = init.map(|e| self.check_expr(e));
        let ty = match (&ann_ty, &init_h) {
            (Some((a, aspan)), Some(h)) => {
                let (a, aspan) = (a.clone(), *aspan);
                self.demand(
                    h.span,
                    &a,
                    &h.ty.clone(),
                    Why::origin(aspan, "expected due to this type"),
                );
                a
            }
            (Some((a, _)), None) => a.clone(),
            (None, Some(h)) => h.ty.clone(),
            (None, None) => Ty::Error,
        };
        let mut binds = Vec::new();
        let hp = self.check_pat(pat, &ty, &mut binds, None);
        for (_, def, _) in &binds {
            self.scope_insert(*def, s.span.end);
        }
        let init_h = init_h.unwrap_or(HirExpr {
            id: s.id,
            span: s.span,
            ty: Ty::Error,
            kind: HirExprKind::Error,
        });
        HirStmt::Let {
            pat: hp,
            init: init_h,
        }
    }
}
