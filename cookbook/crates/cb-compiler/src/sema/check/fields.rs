//! Structs and fields: field access on structs and tuples, and struct literals (including
//! struct-like enum variants), with missing, unknown and repeated fields reported.

use super::{Checker, LitTarget, Why};
use crate::diag::{Applicability, Diagnostic, closest_match};
use crate::sema::hir::*;
use crate::sema::types::*;
use crate::source::Span;
use crate::syntax::ast::{self, Expr};

impl Checker<'_> {
    pub(super) fn check_field(&mut self, e: &Expr, base: &Expr, name: &ast::Ident) -> HirExpr {
        let b = self.check_expr(base);
        self.field_of(e, b, name)
    }

    pub(super) fn field_of(&mut self, e: &Expr, b: HirExpr, name: &ast::Ident) -> HirExpr {
        if name.name.is_empty() {
            return self.err_expr(e);
        }
        match self.shallow(&b.ty) {
            Ty::Adt(def, tn, args) if self.prog.struct_info(def).is_some() => {
                let info = self.prog.struct_info(def).cloned();
                let Some(info) = info else {
                    return self.err_expr(e);
                };
                match info.fields.iter().position(|f| f.name == name.name) {
                    Some(i) => {
                        let map: Vec<(Name, Ty)> = info
                            .generics
                            .iter()
                            .cloned()
                            .zip(args.iter().cloned())
                            .collect();
                        self.index.refs.push((name.span, info.fields[i].def));
                        let ty = info.fields[i].ty.subst(&map);
                        self.mk(e, ty, HirExprKind::Field(Box::new(b), i))
                    }
                    None => {
                        let names: Vec<&str> =
                            info.fields.iter().map(|f| f.name.as_str()).collect();
                        let mut d = Diagnostic::error(
                            "E0203",
                            format!("no field `{}` on type `{tn}`", name.name),
                        )
                        .primary(name.span, "unknown field")
                        .secondary(
                            self.prog.defs[def.0 as usize].span,
                            format!("`{tn}` defined here"),
                        );
                        if let Some(best) = closest_match(&name.name, names.iter().copied()) {
                            d = d.suggest(
                                format!("a field with a similar name exists: `{best}`"),
                                name.span,
                                best,
                                Applicability::MaybeIncorrect,
                            );
                        } else if !names.is_empty() {
                            d = d.note(format!("available fields: {}", names.join(", ")));
                        }
                        self.diags.push(d);
                        self.err_expr(e)
                    }
                }
            }
            Ty::Error => self.err_expr(e),
            Ty::Var(_) => self.needs_annotation(e, "accessing a field"),
            t => {
                let t = self.infer.zonk(&t);
                self.diags.push(
                    Diagnostic::error("E0306", format!("type `{t}` has no fields")).primary(
                        name.span,
                        format!("`{}` is not a field of `{t}`", name.name),
                    ),
                );
                self.err_expr(e)
            }
        }
    }

    pub(super) fn check_struct_lit(
        &mut self,
        e: &Expr,
        path: &ast::Path,
        inits: &[ast::FieldInit],
    ) -> HirExpr {
        // Resolve to (kind, owner display name, fields, generics, def of type, variant index)
        let resolved: Option<LitTarget> = if path.segments.len() == 2 {
            self.resolve_variant(path).and_then(|(ed, vi)| {
                let info = self.prog.enum_info(ed)?.clone();
                let v = &info.variants[vi];
                if v.shape != VariantShape::Struct {
                    let kind = if v.shape == VariantShape::Unit {
                        "unit"
                    } else {
                        "tuple"
                    };
                    self.diags.push(
                        Diagnostic::error(
                            "E0314",
                            format!(
                                "`{}::{}` is a {kind} variant, not a struct variant",
                                info.name, v.name
                            ),
                        )
                        .primary(path.span, format!("{kind} variant")),
                    );
                    return None;
                }
                Some((
                    format!("{}::{}", info.name, v.name),
                    v.fields.clone(),
                    info.generics.clone(),
                    ed,
                    Some(vi),
                ))
            })
        } else {
            let id = &path.segments[0];
            match self.types.get(id.name.as_str()).copied() {
                Some(def) => {
                    self.index.refs.push((id.span, def));
                    self.note_type_use(def);
                    match self.prog.struct_info(def).cloned() {
                        Some(s) => Some((
                            s.name.clone(),
                            s.fields.clone(),
                            s.generics.clone(),
                            def,
                            None,
                        )),
                        None => {
                            self.diags.push(
                                Diagnostic::error(
                                    "E0314",
                                    format!("`{}` is an enum, not a struct", id.name),
                                )
                                .primary(id.span, "enums are built from their variants")
                                .help(format!("use `{}::Variant`", id.name)),
                            );
                            None
                        }
                    }
                }
                None => {
                    if !id.name.is_empty() {
                        let cands: Vec<&str> = self.types.keys().map(|k| k.as_str()).collect();
                        let mut d = Diagnostic::error(
                            "E0202",
                            format!("cannot find struct `{}` in this scope", id.name),
                        )
                        .primary(id.span, "not found");
                        if let Some(b) = closest_match(&id.name, cands) {
                            d = d.suggest(
                                format!("a struct with a similar name exists: `{b}`"),
                                id.span,
                                b,
                                Applicability::MaybeIncorrect,
                            );
                        }
                        self.diags.push(d);
                    }
                    None
                }
            }
        };
        let Some((owner, fields, generics, def, variant)) = resolved else {
            inits.iter().for_each(|f| {
                self.check_expr(&f.value);
            });
            return self.err_expr(e);
        };
        let targs = self.fresh_args(&generics);
        let map: Vec<(Name, Ty)> = generics
            .iter()
            .cloned()
            .zip(targs.iter().cloned())
            .collect();
        let mut out: Vec<(usize, HirExpr)> = Vec::new();
        let mut seen: Vec<(usize, Span)> = Vec::new();
        for init in inits {
            let h = self.check_expr(&init.value);
            let Some(fi) = fields.iter().position(|f| f.name == init.name.name) else {
                if !init.name.name.is_empty() {
                    let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
                    let mut d = Diagnostic::error(
                        "E0203",
                        format!("`{owner}` has no field named `{}`", init.name.name),
                    )
                    .primary(init.name.span, "unknown field");
                    if let Some(best) = closest_match(&init.name.name, names.iter().copied()) {
                        d = d.suggest(
                            format!("a field with a similar name exists: `{best}`"),
                            init.name.span,
                            best,
                            Applicability::MaybeIncorrect,
                        );
                    } else {
                        d = d.note(format!("available fields: {}", names.join(", ")));
                    }
                    self.diags.push(d);
                }
                continue;
            };
            self.index.refs.push((init.name.span, fields[fi].def));
            if let Some((_, first)) = seen.iter().find(|(i, _)| *i == fi) {
                self.diags.push(
                    Diagnostic::error(
                        "E0313",
                        format!("field `{}` is specified more than once", init.name.name),
                    )
                    .primary(init.name.span, "used more than once")
                    .secondary(*first, "first use of the field"),
                );
                continue;
            }
            seen.push((fi, init.name.span));
            let fty = fields[fi].ty.subst(&map);
            self.demand(
                h.span,
                &fty,
                &h.ty.clone(),
                Why::origin(
                    self.prog.defs[fields[fi].def.0 as usize].span,
                    &format!("field `{}` is declared as `{fty}`", init.name.name),
                ),
            );
            out.push((fi, h));
        }
        let missing: Vec<&str> = fields
            .iter()
            .enumerate()
            .filter(|(i, _)| !seen.iter().any(|(s, _)| s == i))
            .map(|(_, f)| f.name.as_str())
            .collect();
        if !missing.is_empty() {
            let list = missing
                .iter()
                .map(|m| format!("`{m}`"))
                .collect::<Vec<_>>()
                .join(", ");
            self.diags.push(
                Diagnostic::error(
                    "E0312",
                    format!(
                        "missing {} in initialiser of `{owner}`: {list}",
                        if missing.len() == 1 {
                            "field"
                        } else {
                            "fields"
                        }
                    ),
                )
                .primary(path.span, format!("missing {list}")),
            );
        }
        let name: Name = Name::from(owner.split("::").next().unwrap_or(&owner));
        let ty = Ty::Adt(def, name, targs);
        match variant {
            Some(vi) => self.mk(
                e,
                ty,
                HirExprKind::Variant {
                    enum_def: def,
                    variant: vi,
                    fields: out,
                },
            ),
            None => self.mk(e, ty, HirExprKind::Struct { def, fields: out }),
        }
    }
}
