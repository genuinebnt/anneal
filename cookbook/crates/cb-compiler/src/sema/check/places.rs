//! Places and assignment: what may stand on the left of `=` (`x`, `p.f`, `t.0`, `a[i]`).
//!
//! A place's root local must be declared `mut`. Assignment also records that the local was mutated,
//! which the unused-`mut` warning in `scopes.rs` reads.

use super::{Checker, Why, peel};
use crate::diag::{Applicability, Diagnostic};
use crate::sema::hir::*;
use crate::sema::types::*;
use crate::source::Span;
use crate::syntax::ast::{BinOp, Expr, ExprKind};

impl Checker<'_> {
    /// Check an assignable place (`x`, `p.f`, `t.0`, `a[i]`). Returns the typed place and
    /// its root local; reports E0317 for non-places and E0316 for immutable roots.
    pub(super) fn check_place(&mut self, e: &Expr, mark_used: bool) -> Option<(HirExpr, DefId)> {
        let (h, root) = self.place_inner(e, mark_used)?;
        if let Some(l) = self.locals.get_mut(&root) {
            l.mutated = true;
            if !l.mutable {
                let (name, nspan, dspan, is_param) =
                    (l.name.clone(), l.name_span, l.decl_span, l.is_param);
                let direct = matches!(peel(e).kind, ExprKind::Path(_));
                let msg = if direct {
                    format!("cannot assign to `{name}`, as it is not declared as mutable")
                } else {
                    format!("cannot mutate through `{name}`, as it is not declared as mutable")
                };
                let what = if is_param { "parameter" } else { "binding" };
                self.diags.push(
                    Diagnostic::error("E0316", msg)
                        .primary(e.span, "cannot assign")
                        .secondary(nspan, format!("this {what} is not mutable"))
                        .suggest(
                            format!("consider declaring `{name}` as mutable: `mut {name}`"),
                            Span::point(dspan.start as usize),
                            "mut ",
                            Applicability::MachineApplicable,
                        ),
                );
            }
        }
        Some((h, root))
    }

    fn place_inner(&mut self, e: &Expr, mark_used: bool) -> Option<(HirExpr, DefId)> {
        let e = peel(e);
        match &e.kind {
            ExprKind::Path(p) if p.segments.len() == 1 => {
                let id = &p.segments[0];
                if let Some(def) = self.lookup_local(&id.name) {
                    let l = self.locals.get_mut(&def)?;
                    l.used |= mark_used;
                    let ty = l.ty.clone();
                    self.index.refs.push((id.span, def));
                    return Some((self.mk(e, ty, HirExprKind::Local(def)), def));
                }
                let h = self.check_expr(e);
                if !h.ty.is_error() {
                    self.invalid_target(e, "only variables can be assigned to");
                }
                None
            }
            ExprKind::Field(base, name) => {
                let (b, root) = self.place_inner(base, mark_used)?;
                let h = self.field_of(e, b, name);
                (!h.ty.is_error()).then_some((h, root))
            }
            ExprKind::TupleField(base, n, nspan) => {
                let (b, root) = self.place_inner(base, mark_used)?;
                match self.shallow(&b.ty) {
                    Ty::Tuple(ts) if (*n as usize) < ts.len() => {
                        let t = ts[*n as usize].clone();
                        Some((
                            self.mk(e, t, HirExprKind::TupleField(Box::new(b), *n as usize)),
                            root,
                        ))
                    }
                    Ty::Error => None,
                    t => {
                        let t = self.infer.zonk(&t);
                        self.diags.push(
                            Diagnostic::error(
                                "E0318",
                                format!("tuple index {n} is out of range for `{t}`"),
                            )
                            .primary(*nspan, "no such element"),
                        );
                        None
                    }
                }
            }
            ExprKind::Index(base, idx) => {
                let (b, root) = self.place_inner(base, mark_used)?;
                let i = self.check_expr(idx);
                self.demand(
                    i.span,
                    &Ty::Int,
                    &i.ty.clone(),
                    Why::msg("array indices must be `int`"),
                );
                match self.shallow(&b.ty) {
                    Ty::Array(t) => Some((
                        self.mk(e, *t, HirExprKind::Index(Box::new(b), Box::new(i))),
                        root,
                    )),
                    Ty::Error => None,
                    t => {
                        let t = self.infer.zonk(&t);
                        self.diags.push(
                            Diagnostic::error(
                                "E0307",
                                format!("cannot index into a value of type `{t}`"),
                            )
                            .primary(base.span, "not an array"),
                        );
                        None
                    }
                }
            }
            _ => {
                self.check_expr(e);
                self.invalid_target(e, "this expression cannot be assigned to");
                None
            }
        }
    }

    fn invalid_target(&mut self, e: &Expr, why: &str) {
        self.diags.push(
            Diagnostic::error("E0317", "invalid left-hand side of assignment").primary(e.span, why.to_string()).note("assignable places are variables, struct fields, tuple fields and array elements"),
        );
    }

    pub(super) fn check_assign(
        &mut self,
        e: &Expr,
        op: Option<BinOp>,
        target: &Expr,
        value: &Expr,
    ) -> HirExpr {
        let hv = self.check_expr(value);
        let Some((ht, _)) = self.check_place(target, false) else {
            return self.err_expr(e);
        };
        match op {
            None => {
                self.demand(
                    value.span,
                    &ht.ty.clone(),
                    &hv.ty.clone(),
                    Why::origin(
                        target.span,
                        &format!(
                            "expected due to the type of this place: `{}`",
                            self.infer.zonk(&ht.ty)
                        ),
                    ),
                );
            }
            Some(op) => {
                let res = self.binary_ty(e, op, &ht, &hv);
                self.demand(e.span, &ht.ty.clone(), &res, Why::default());
            }
        }
        self.mk(
            e,
            Ty::Unit,
            HirExprKind::Assign {
                op,
                target: Box::new(ht),
                value: Box::new(hv),
            },
        )
    }
}
