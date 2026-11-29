//! Expressions: `check_expr`, the dispatcher every other part of the checker calls back into.
//!
//! Small cases are handled inline. Larger ones (names, calls, places, fields, control flow) go to
//! their own files. That mutual recursion is the shape of a type checker, not a tangle.

use super::{Checker, LoopCtx, Why, peel, plural};
use crate::diag::{Applicability, Diagnostic};
use crate::sema::hir::*;
use crate::sema::types::*;
use crate::source::Span;
use crate::syntax::ast::{BinOp, Expr, ExprKind, Lit};

impl Checker<'_> {
    pub(super) fn check_expr(&mut self, e: &Expr) -> HirExpr {
        match &e.kind {
            ExprKind::Error => self.err_expr(e),
            ExprKind::Lit(l) => {
                let ty = match l {
                    Lit::Int(_) => Ty::Int,
                    Lit::Bool(_) => Ty::Bool,
                    Lit::Str(_) => Ty::Str,
                    Lit::Unit => Ty::Unit,
                };
                self.mk(e, ty, HirExprKind::Lit(l.clone()))
            }
            ExprKind::Paren(inner) => self.check_expr(inner),
            ExprKind::Path(p) => {
                if p.segments.len() == 1 {
                    self.check_name(e, &p.segments[0])
                } else {
                    self.check_variant_value(e, p)
                }
            }
            ExprKind::Unary(op, a) => self.check_unary(e, *op, a),
            ExprKind::Binary(op, a, b) => {
                let (ha, hb) = (self.check_expr(a), self.check_expr(b));
                if matches!(op, BinOp::Div | BinOp::Rem)
                    && let ExprKind::Lit(Lit::Int(0)) = peel(b).kind
                {
                    self.diags.push(
                        Diagnostic::warning(
                            "W0516",
                            "this operation will always trap: division by zero",
                        )
                        .primary(b.span, "the divisor is the literal `0`"),
                    );
                }
                let ty = self.binary_ty(e, *op, &ha, &hb);
                self.mk(e, ty, HirExprKind::Binary(*op, Box::new(ha), Box::new(hb)))
            }
            ExprKind::Assign { op, target, value } => self.check_assign(e, *op, target, value),
            ExprKind::Call { callee, args } => self.check_call(e, callee, args),
            ExprKind::MethodCall { recv, method, args } => self.check_method(e, recv, method, args),
            ExprKind::Field(base, name) => self.check_field(e, base, name),
            ExprKind::TupleField(base, n, nspan) => {
                let b = self.check_expr(base);
                match self.shallow(&b.ty) {
                    Ty::Tuple(ts) => match ts.get(*n as usize) {
                        Some(t) => {
                            let t = t.clone();
                            self.mk(e, t, HirExprKind::TupleField(Box::new(b), *n as usize))
                        }
                        None => {
                            self.diags.push(
                                Diagnostic::error(
                                    "E0318",
                                    format!("tuple index {n} is out of range"),
                                )
                                .primary(
                                    *nspan,
                                    format!("the tuple has only {}", plural(ts.len(), "element")),
                                )
                                .note(format!("the tuple has type `{}`", Ty::Tuple(ts.clone()))),
                            );
                            self.err_expr(e)
                        }
                    },
                    Ty::Error => self.err_expr(e),
                    Ty::Var(_) => self.needs_annotation(e, "tuple access"),
                    t => {
                        let t = self.infer.zonk(&t);
                        self.diags.push(
                            Diagnostic::error("E0306", format!("type `{t}` is not a tuple"))
                                .primary(e.span, "tuple fields (`.0`) need a tuple"),
                        );
                        self.err_expr(e)
                    }
                }
            }
            ExprKind::Index(base, idx) => {
                let (b, i) = (self.check_expr(base), self.check_expr(idx));
                self.demand(
                    i.span,
                    &Ty::Int,
                    &i.ty.clone(),
                    Why::msg("array indices must be `int`"),
                );
                match self.shallow(&b.ty) {
                    Ty::Array(t) => self.mk(e, *t, HirExprKind::Index(Box::new(b), Box::new(i))),
                    Ty::Error => self.err_expr(e),
                    Ty::Var(_) => self.needs_annotation(e, "indexing"),
                    t => {
                        let t = self.infer.zonk(&t);
                        let mut d = Diagnostic::error(
                            "E0307",
                            format!("cannot index into a value of type `{t}`"),
                        )
                        .primary(base.span, "not an array");
                        if t == Ty::Str {
                            d = d.help("use `chars(s)` to get an array of characters");
                        }
                        self.diags.push(d);
                        self.err_expr(e)
                    }
                }
            }
            ExprKind::Struct { path, fields } => self.check_struct_lit(e, path, fields),
            ExprKind::Tuple(xs) => {
                let hs: Vec<HirExpr> = xs.iter().map(|x| self.check_expr(x)).collect();
                let ty = Ty::Tuple(hs.iter().map(|h| h.ty.clone()).collect());
                self.mk(e, ty, HirExprKind::Tuple(hs))
            }
            ExprKind::Array(xs) => {
                let elem = self.fresh();
                let mut hs = Vec::new();
                for x in xs {
                    let h = self.check_expr(x);
                    self.demand(
                        h.span,
                        &elem,
                        &h.ty.clone(),
                        Why::msg("array elements must all have the same type"),
                    );
                    hs.push(h);
                }
                self.mk(e, Ty::Array(Box::new(elem)), HirExprKind::Array(hs))
            }
            ExprKind::If { cond, then, els } => self.check_if(e, cond, then, els.as_deref()),
            ExprKind::Match { scrut, arms } => self.check_match(e, scrut, arms),
            ExprKind::Block(b) => {
                let h = self.check_block(b);
                HirExpr { id: e.id, ..h }
            }
            ExprKind::While { cond, body } => {
                let c = self.check_expr(cond);
                self.demand(
                    c.span,
                    &Ty::Bool,
                    &c.ty.clone(),
                    Why::msg("`while` condition must be `bool`"),
                );
                if let ExprKind::Lit(Lit::Bool(true)) = peel(cond).kind {
                    let kw = Span::new(e.span.start as usize, cond.span.end as usize);
                    self.diags.push(
                        Diagnostic::warning("W0510", "denote infinite loops with `loop`")
                            .primary(kw, "`while true`")
                            .suggest(
                                "use `loop` instead",
                                kw,
                                "loop",
                                Applicability::MachineApplicable,
                            ),
                    );
                }
                self.loops.push(LoopCtx {
                    is_loop: false,
                    break_ty: None,
                    has_break: false,
                });
                let b = self.check_block(body);
                self.loops.pop();
                self.demand(
                    body.span,
                    &Ty::Unit,
                    &b.ty.clone(),
                    Why::msg("the body of a loop must have type `()`"),
                );
                let hb = HirExpr { id: body.id, ..b };
                self.mk(e, Ty::Unit, HirExprKind::While(Box::new(c), Box::new(hb)))
            }
            ExprKind::Loop(body) => {
                self.loops.push(LoopCtx {
                    is_loop: true,
                    break_ty: None,
                    has_break: false,
                });
                let b = self.check_block(body);
                let ctx = self.loops.pop();
                self.demand(
                    body.span,
                    &Ty::Unit,
                    &b.ty.clone(),
                    Why::msg("the body of a loop must have type `()`"),
                );
                let ty = match ctx {
                    Some(c) if c.has_break => c.break_ty.unwrap_or(Ty::Unit),
                    _ => Ty::Never,
                };
                let hb = HirExpr { id: body.id, ..b };
                self.mk(e, ty, HirExprKind::Loop(Box::new(hb)))
            }
            ExprKind::Break(v) => self.check_break(e, v.as_deref()),
            ExprKind::Continue => {
                if self.loops.is_empty() {
                    self.outside_loop(e, "continue");
                }
                self.mk(e, Ty::Never, HirExprKind::Continue)
            }
            ExprKind::Return(v) => {
                let hv = v.as_ref().map(|x| self.check_expr(x));
                match self.ret_ty.clone() {
                    None => {
                        self.diags.push(
                            Diagnostic::error("E0215", "`return` outside of a function")
                                .primary(e.span, "cannot return from a constant initialiser"),
                        );
                    }
                    Some(ret) => {
                        let why = Why {
                            origin: self.ret_origin.clone(),
                            ..Why::default()
                        };
                        match &hv {
                            Some(h) => {
                                self.demand(h.span, &ret, &h.ty.clone(), why);
                            }
                            None => {
                                self.demand(e.span, &ret, &Ty::Unit, why);
                            }
                        }
                    }
                }
                self.mk(e, Ty::Never, HirExprKind::Return(hv.map(Box::new)))
            }
            ExprKind::Cast(a, t) => {
                let h = self.check_expr(a);
                let g = self.generics.clone();
                let target = self.lower_type(t, &g);
                match (self.shallow(&h.ty), &target) {
                    (Ty::Bool, Ty::Int) => self.mk(e, Ty::Int, HirExprKind::Cast(Box::new(h))),
                    (Ty::Int, Ty::Int) => {
                        self.diags.push(
                            Diagnostic::warning("W0512", "casting `int` as `int` is redundant")
                                .primary(e.span, "this cast does nothing")
                                .suggest(
                                    "remove the cast",
                                    Span::new(a.span.end as usize, e.span.end as usize),
                                    "",
                                    Applicability::MachineApplicable,
                                ),
                        );
                        h
                    }
                    (Ty::Error, _) | (_, Ty::Error) => self.err_expr(e),
                    (from, to) => {
                        let from = self.infer.zonk(&from);
                        let mut d =
                            Diagnostic::error("E0309", format!("cannot cast `{from}` as `{to}`"))
                                .primary(e.span, "invalid cast")
                                .note("`as` only converts `bool` to `int`");
                        if from == Ty::Int && *to == Ty::Bool {
                            d = d.help("compare with `!= 0` instead");
                        }
                        self.diags.push(d);
                        self.err_expr(e)
                    }
                }
            }
        }
    }
}
