//! Names: local variables, items and enum variants used as values.
//!
//! An unknown name gets a "did you mean" suggestion from the names in scope. A generic item is
//! instantiated with fresh type variables each time it is named.

use super::Checker;
use crate::diag::{Applicability, Diagnostic, closest_match};
use crate::sema::hir::*;
use crate::sema::types::*;
use crate::syntax::ast::{self, Expr};

impl Checker<'_> {
    fn unresolved(&mut self, id: &ast::Ident) {
        let n = id.name.as_str();
        let mut cands: Vec<&str> = self.visible_local_names();
        cands.extend(self.values.keys().map(|k| k.as_str()));
        cands.extend(Builtin::ALL.iter().map(|b| b.name()));
        let best = closest_match(n, cands);
        let mut d = Diagnostic::error("E0201", format!("cannot find value `{n}` in this scope"))
            .primary(id.span, "not found in this scope");
        // Variants must be qualified; point learners at `Enum::Variant`.
        let variant = self
            .prog
            .defs
            .iter()
            .find(|d| d.kind == DefKind::Variant && d.name == n && d.parent.is_some())
            .and_then(|d| d.parent)
            .map(|p| self.prog.defs[p.0 as usize].name.clone());
        if let Some(en) = variant {
            d = d.suggest(
                format!("enum variants are qualified: `{en}::{n}`"),
                id.span,
                format!("{en}::{n}"),
                Applicability::MaybeIncorrect,
            );
        } else if let Some(b) = best {
            d = d.suggest(
                format!("a local variable or function with a similar name exists: `{b}`"),
                id.span,
                b,
                Applicability::MaybeIncorrect,
            );
        }
        self.diags.push(d);
    }

    pub(super) fn check_name(&mut self, e: &Expr, id: &ast::Ident) -> HirExpr {
        let n = id.name.as_str();
        if n.is_empty() {
            return self.err_expr(e);
        }
        if let Some(def) = self.lookup_local(n) {
            let l = self.locals.get_mut(&def);
            let ty = match l {
                Some(l) => {
                    l.used = true;
                    l.ty.clone()
                }
                None => Ty::Error,
            };
            self.index.refs.push((id.span, def));
            return self.mk(e, ty, HirExprKind::Local(def));
        }
        if let Some(&def) = self.values.get(n) {
            self.index.refs.push((id.span, def));
            self.note_use(def);
            return match self.prog.defs[def.0 as usize].kind {
                DefKind::Fn => {
                    let (targs, ps, r) = self.instantiate(def);
                    self.mk(e, Ty::Fn(ps, Box::new(r)), HirExprKind::Fn(def, targs))
                }
                _ => {
                    let ty = self.prog.defs[def.0 as usize]
                        .ty
                        .clone()
                        .unwrap_or(Ty::Error);
                    self.mk(e, ty, HirExprKind::Const(def))
                }
            };
        }
        if let Some(&def) = self.types.get(n) {
            self.index.refs.push((id.span, def));
            self.note_type_use(def);
            let (what, help) = if self.prog.defs[def.0 as usize].kind == DefKind::Struct {
                (
                    "struct",
                    format!("construct it with `{n} {{ field: value, .. }}`"),
                )
            } else {
                ("enum", format!("use a variant: `{n}::Variant`"))
            };
            self.diags.push(
                Diagnostic::error("E0217", format!("expected value, found {what} `{n}`"))
                    .primary(id.span, format!("`{n}` is a type, not a value"))
                    .help(help),
            );
            return self.err_expr(e);
        }
        if Builtin::from_name(n).is_some() {
            self.diags.push(
                Diagnostic::error(
                    "E0218",
                    format!("built-in function `{n}` cannot be used as a value"),
                )
                .primary(id.span, "only calls are allowed")
                .help("wrap it in your own function to pass it around"),
            );
            return self.err_expr(e);
        }
        self.unresolved(id);
        self.err_expr(e)
    }

    /// Fresh type arguments plus the substituted signature of a generic function.
    fn instantiate(&mut self, def: DefId) -> (Vec<Ty>, Vec<Ty>, Ty) {
        let Some(sig) = self.sigs.get(&def) else {
            return (vec![], vec![], Ty::Error);
        };
        let (generics, params, ret) = (sig.generics.clone(), sig.params.clone(), sig.ret.clone());
        let targs = self.fresh_args(&generics);
        let map: Vec<(Name, Ty)> = generics.into_iter().zip(targs.iter().cloned()).collect();
        (
            targs,
            params.iter().map(|p| p.subst(&map)).collect(),
            ret.subst(&map),
        )
    }

    /// Resolve `Enum::Variant`, reporting problems. Returns (enum def, variant index).
    pub(in crate::sema) fn resolve_variant(&mut self, p: &ast::Path) -> Option<(DefId, usize)> {
        let (en, vn) = (&p.segments[0], p.segments.get(1)?);
        if en.name.is_empty() || vn.name.is_empty() {
            return None;
        }
        let Some(&edef) = self.types.get(en.name.as_str()) else {
            let cands: Vec<&str> = self.types.keys().map(|k| k.as_str()).collect();
            let mut d = Diagnostic::error(
                "E0202",
                format!("cannot find type `{}` in this scope", en.name),
            )
            .primary(en.span, "not found");
            if let Some(b) = closest_match(&en.name, cands) {
                d = d.suggest(
                    format!("a type with a similar name exists: `{b}`"),
                    en.span,
                    b,
                    Applicability::MaybeIncorrect,
                );
            }
            self.diags.push(d);
            return None;
        };
        self.index.refs.push((en.span, edef));
        self.note_type_use(edef);
        let Some(info) = self.prog.enum_info(edef) else {
            self.diags.push(
                Diagnostic::error("E0204", format!("`{}` is a struct, not an enum", en.name))
                    .primary(en.span, "only enums have variants"),
            );
            return None;
        };
        let names: Vec<&str> = info.variants.iter().map(|v| v.name.as_str()).collect();
        if let Some(i) = names.iter().position(|n| *n == vn.name) {
            let vdef = info.variants[i].def;
            self.index.refs.push((vn.span, vdef));
            return Some((edef, i));
        }
        let mut d = Diagnostic::error(
            "E0204",
            format!(
                "no variant named `{}` found for enum `{}`",
                vn.name, en.name
            ),
        )
        .primary(vn.span, "unknown variant");
        if let Some(b) = closest_match(&vn.name, names.iter().copied()) {
            d = d.suggest(
                format!("a variant with a similar name exists: `{b}`"),
                vn.span,
                b,
                Applicability::MaybeIncorrect,
            );
        }
        d = d.note(format!(
            "`{}` has the variants: {}",
            en.name,
            names.join(", ")
        ));
        self.diags.push(d);
        None
    }

    pub(super) fn check_variant_value(&mut self, e: &Expr, p: &ast::Path) -> HirExpr {
        let Some((edef, vi)) = self.resolve_variant(p) else {
            return self.err_expr(e);
        };
        let info = self.prog.enum_info(edef).cloned();
        let Some(info) = info else {
            return self.err_expr(e);
        };
        let v = &info.variants[vi];
        if v.shape != VariantShape::Unit {
            let (kind, hint) = match v.shape {
                VariantShape::Tuple => {
                    ("tuple", format!("call it: `{}::{}(..)`", info.name, v.name))
                }
                _ => (
                    "struct",
                    format!("construct it: `{}::{} {{ .. }}`", info.name, v.name),
                ),
            };
            self.diags.push(
                Diagnostic::error(
                    "E0314",
                    format!(
                        "expected value, found {kind} variant `{}::{}`",
                        info.name, v.name
                    ),
                )
                .primary(e.span, "this variant has fields".to_string())
                .help(hint),
            );
            return self.err_expr(e);
        }
        let args = self.fresh_args(&info.generics);
        self.mk(
            e,
            Ty::Adt(edef, Name::from(info.name.as_str()), args),
            HirExprKind::Variant {
                enum_def: edef,
                variant: vi,
                fields: vec![],
            },
        )
    }
}
