//! Calls: function calls, variant constructors, methods and the built-in functions.
//!
//! A wrong argument count is one error that points at the definition. Otherwise each argument
//! is checked against its (instantiated) parameter type, so every bad argument gets its own error.

use super::{Checker, Why, peel, plural};
use crate::diag::{Applicability, Diagnostic, closest_match};
use crate::sema::hir::*;
use crate::sema::types::*;
use crate::source::Span;
use crate::syntax::ast::{self, Expr, ExprKind};

impl Checker<'_> {
    fn check_args(
        &mut self,
        call: &Expr,
        params: &[Ty],
        args: &[Expr],
        def_span: Option<Span>,
        what: &str,
    ) -> Vec<HirExpr> {
        let hs: Vec<HirExpr> = args.iter().map(|a| self.check_expr(a)).collect();
        if hs.len() != params.len() {
            let mut d = Diagnostic::error(
                "E0302",
                format!(
                    "this {what} takes {} but {} {} supplied",
                    plural(params.len(), "argument"),
                    hs.len(),
                    if hs.len() == 1 { "was" } else { "were" }
                ),
            )
            .primary(
                call.span,
                format!(
                    "expected {}, found {}",
                    plural(params.len(), "argument"),
                    hs.len()
                ),
            );
            if let Some(s) = def_span {
                d = d.secondary(s, format!("{what} defined here"));
            }
            self.diags.push(d);
            return hs;
        }
        for (h, p) in hs.iter().zip(params) {
            self.demand(h.span, p, &h.ty.clone(), Why::default());
        }
        hs
    }

    pub(super) fn check_call(&mut self, e: &Expr, callee: &Expr, args: &[Expr]) -> HirExpr {
        if let ExprKind::Path(p) = &peel(callee).kind {
            if p.segments.len() == 2 {
                return self.check_variant_ctor(e, p, args);
            }
            let n = p.segments[0].name.as_str();
            if self.lookup_local(n).is_none()
                && !self.values.contains_key(n)
                && let Some(b) = Builtin::from_name(n)
            {
                let refs: Vec<&Expr> = args.iter().collect();
                return self.check_builtin(e, b, &refs);
            }
        }
        let c = self.check_expr(callee);
        let def_span = match &c.kind {
            HirExprKind::Fn(d, _) => Some(self.prog.defs[d.0 as usize].span),
            _ => None,
        };
        match self.shallow(&c.ty) {
            Ty::Fn(ps, r) => {
                let hs = self.check_args(e, &ps, args, def_span, "function");
                self.mk(e, *r, HirExprKind::Call(Box::new(c), hs))
            }
            Ty::Error => {
                args.iter().for_each(|a| {
                    self.check_expr(a);
                });
                self.err_expr(e)
            }
            t => {
                args.iter().for_each(|a| {
                    self.check_expr(a);
                });
                let t = self.infer.zonk(&t);
                if matches!(t, Ty::Var(_)) {
                    return self.needs_annotation(e, "calling it");
                }
                self.diags.push(
                    Diagnostic::error("E0303", format!("expected function, found `{t}`"))
                        .primary(callee.span, "this is not a function"),
                );
                self.err_expr(e)
            }
        }
    }

    fn check_variant_ctor(&mut self, e: &Expr, p: &ast::Path, args: &[Expr]) -> HirExpr {
        let Some((edef, vi)) = self.resolve_variant(p) else {
            args.iter().for_each(|a| {
                self.check_expr(a);
            });
            return self.err_expr(e);
        };
        let Some(info) = self.prog.enum_info(edef).cloned() else {
            return self.err_expr(e);
        };
        let v = &info.variants[vi];
        if v.shape != VariantShape::Tuple {
            args.iter().for_each(|a| {
                self.check_expr(a);
            });
            let kind = if v.shape == VariantShape::Unit {
                "unit"
            } else {
                "struct"
            };
            let hint = if v.shape == VariantShape::Unit {
                format!("use `{}::{}` without parentheses", info.name, v.name)
            } else {
                format!("construct it: `{}::{} {{ .. }}`", info.name, v.name)
            };
            self.diags.push(
                Diagnostic::error(
                    "E0314",
                    format!(
                        "`{}::{}` is a {kind} variant and cannot be called",
                        info.name, v.name
                    ),
                )
                .primary(e.span, format!("{kind} variant"))
                .help(hint),
            );
            return self.err_expr(e);
        }
        let targs = self.fresh_args(&info.generics);
        let map: Vec<(Name, Ty)> = info
            .generics
            .iter()
            .cloned()
            .zip(targs.iter().cloned())
            .collect();
        let ptys: Vec<Ty> = v.fields.iter().map(|f| f.ty.subst(&map)).collect();
        let vspan = self.prog.defs[v.def.0 as usize].span;
        let hs = self.check_args(e, &ptys, args, Some(vspan), "variant");
        let fields = hs.into_iter().enumerate().collect();
        self.mk(
            e,
            Ty::Adt(edef, Name::from(info.name.as_str()), targs),
            HirExprKind::Variant {
                enum_def: edef,
                variant: vi,
                fields,
            },
        )
    }

    pub(super) fn check_method(
        &mut self,
        e: &Expr,
        recv: &Expr,
        method: &ast::Ident,
        args: &[Expr],
    ) -> HirExpr {
        let b = match method.name.as_str() {
            "len" => Builtin::Len,
            "push" => Builtin::Push,
            "pop" => Builtin::Pop,
            "to_str" => Builtin::ToStr,
            "chars" => Builtin::Chars,
            "" => return self.err_expr(e),
            n => {
                self.check_expr(recv);
                args.iter().for_each(|a| {
                    self.check_expr(a);
                });
                let mut d = Diagnostic::error("E0308", format!("no method named `{n}` found"))
                    .primary(method.span, "unknown method")
                    .note("methods are sugar for built-ins: len, push, pop, to_str, chars");
                if let Some(best) = closest_match(n, ["len", "push", "pop", "to_str", "chars"]) {
                    d = d.suggest(
                        format!("a method with a similar name exists: `{best}`"),
                        method.span,
                        best,
                        Applicability::MaybeIncorrect,
                    );
                }
                self.diags.push(d);
                return self.err_expr(e);
            }
        };
        let mut all: Vec<&Expr> = vec![recv];
        all.extend(args.iter());
        self.check_builtin(e, b, &all)
    }

    fn is_place_syntax(e: &Expr) -> bool {
        match &peel(e).kind {
            ExprKind::Path(p) => p.segments.len() == 1,
            ExprKind::Field(b, _) | ExprKind::TupleField(b, ..) | ExprKind::Index(b, _) => {
                Self::is_place_syntax(b)
            }
            _ => false,
        }
    }

    fn check_builtin(&mut self, e: &Expr, b: Builtin, args: &[&Expr]) -> HirExpr {
        let (min, max) = match b {
            Builtin::Println => (0, 1),
            Builtin::Assert => (1, 2),
            Builtin::Push => (2, 2),
            _ => (1, 1),
        };
        if args.len() < min || args.len() > max {
            args.iter().for_each(|a| {
                self.check_expr(a);
            });
            let want = if min == max {
                plural(min, "argument")
            } else {
                format!("{min} or {max} arguments")
            };
            self.diags.push(
                Diagnostic::error(
                    "E0302",
                    format!(
                        "the built-in `{}` takes {want} but {} {} supplied",
                        b.name(),
                        args.len(),
                        if args.len() == 1 { "was" } else { "were" }
                    ),
                )
                .primary(e.span, format!("expected {want}")),
            );
            return self.err_expr(e);
        }
        let mutating = matches!(b, Builtin::Push | Builtin::Pop);
        let mut hs = Vec::new();
        if let Some(a0) = args.first() {
            let first = if mutating && Self::is_place_syntax(a0) {
                self.check_place(a0, true).map(|(h, _)| h)
            } else {
                Some(self.check_expr(a0))
            };
            hs.push(first.unwrap_or_else(|| self.err_expr(a0)));
        }
        for a in args.iter().skip(1) {
            hs.push(self.check_expr(a));
        }
        let ty = match b {
            Builtin::Print | Builtin::Println => {
                if let Some(h) = hs.first() {
                    match self.shallow(&h.ty) {
                        Ty::Int | Ty::Bool | Ty::Str | Ty::Unit | Ty::Error | Ty::Never => {}
                        Ty::Var(_) => {
                            self.needs_annotation(args[0], "printing");
                        }
                        t => {
                            let t = self.infer.zonk(&t);
                            self.diags.push(
                                Diagnostic::error(
                                    "E0324",
                                    format!("cannot print a value of type `{t}`"),
                                )
                                .primary(
                                    h.span,
                                    "only `int`, `bool`, `str` and `()` can be printed",
                                )
                                .help("convert with `to_str(..)` or print the parts"),
                            );
                        }
                    }
                }
                Ty::Unit
            }
            Builtin::Assert => {
                let c = hs[0].clone();
                self.demand(
                    c.span,
                    &Ty::Bool,
                    &c.ty,
                    Why::msg("`assert` needs a `bool` condition"),
                );
                if let Some(m) = hs.get(1) {
                    let m = m.clone();
                    self.demand(
                        m.span,
                        &Ty::Str,
                        &m.ty,
                        Why::msg("the `assert` message must be `str`"),
                    );
                }
                Ty::Unit
            }
            Builtin::Panic => {
                let m = hs[0].clone();
                self.demand(
                    m.span,
                    &Ty::Str,
                    &m.ty,
                    Why::msg("`panic` takes a `str` message"),
                );
                Ty::Never
            }
            Builtin::ToStr => match self.shallow(&hs[0].ty) {
                Ty::Int | Ty::Bool | Ty::Str | Ty::Error | Ty::Never => Ty::Str,
                t => {
                    let t = self.infer.zonk(&t);
                    self.diags.push(
                        Diagnostic::error(
                            "E0324",
                            format!("cannot convert a value of type `{t}` to `str`"),
                        )
                        .primary(hs[0].span, "`to_str` accepts `int`, `bool` and `str`"),
                    );
                    Ty::Str
                }
            },
            Builtin::Len => match self.shallow(&hs[0].ty) {
                Ty::Array(_) | Ty::Str | Ty::Error | Ty::Never => Ty::Int,
                t => {
                    let t = self.infer.zonk(&t);
                    self.diags.push(
                        Diagnostic::error("E0324", format!("cannot take the length of `{t}`"))
                            .primary(hs[0].span, "`len` accepts arrays and `str`"),
                    );
                    Ty::Int
                }
            },
            Builtin::Chars => {
                let s = hs[0].clone();
                self.demand(s.span, &Ty::Str, &s.ty, Why::msg("`chars` needs a `str`"));
                Ty::Array(Box::new(Ty::Str))
            }
            Builtin::Push | Builtin::Pop => {
                let elem = self.fresh();
                let want = Ty::Array(Box::new(elem.clone()));
                let a = hs[0].clone();
                match self.shallow(&a.ty) {
                    Ty::Array(_) | Ty::Var(_) | Ty::Error | Ty::Never => {
                        self.demand(a.span, &want, &a.ty, Why::default());
                    }
                    t => {
                        let t = self.infer.zonk(&t);
                        self.diags.push(
                            Diagnostic::error(
                                "E0324",
                                format!("`{}` needs an array, found `{t}`", b.name()),
                            )
                            .primary(a.span, "not an array"),
                        );
                    }
                }
                if b == Builtin::Push {
                    let v = hs[1].clone();
                    self.demand(
                        v.span,
                        &elem,
                        &v.ty,
                        Why::msg("pushed value does not match the array's element type"),
                    );
                    Ty::Unit
                } else {
                    elem
                }
            }
        };
        self.mk(e, ty, HirExprKind::Builtin(b, hs))
    }
}
