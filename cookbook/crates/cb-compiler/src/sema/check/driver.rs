//! The driver: check every function and const body, then the whole-program checks.
//!
//! For each body it resets the per-body state, checks the block against the declared return type,
//! then zonks the types, reports variables that stayed unsolved and runs pattern analysis.
//! After all bodies: `main` must exist with the right shape, consts must not form a cycle,
//! and items that `main` never reaches get a dead-code warning.

use super::{Checker, Why, erase_vars};
use crate::diag::Diagnostic;
use crate::sema::CheckResult;
use crate::sema::exhaustive;
use crate::sema::hir::*;
use crate::sema::index::{IndexNode, IndexNodeKind};
use crate::sema::types::*;
use crate::sema::unify::Infer;
use crate::source::Span;
use crate::syntax::ast::{self, ItemKind};
use std::collections::HashSet;

impl Checker<'_> {
    pub(super) fn check_bodies(&mut self) {
        let m = self.m;
        for (ix, item) in m.items.iter().enumerate() {
            let Some(def) = self.item_defs[ix] else {
                continue;
            };
            self.cur_item = Some(def);
            match &item.kind {
                ItemKind::Fn(f) => self.check_fn(def, f, item.span),
                ItemKind::Const(c) => self.check_const(def, c, item.span),
                _ => {}
            }
        }
        self.cur_item = None;
    }

    fn reset_body(&mut self) {
        self.infer = Infer::new();
        self.scopes.clear();
        self.locals.clear();
        self.loops.clear();
    }

    fn check_fn(&mut self, def: DefId, f: &ast::FnDecl, span: Span) {
        self.reset_body();
        let Some(sig) = self.sigs.get(&def) else {
            return;
        };
        let (generics, ptys, ret, ret_span) = (
            sig.generics.clone(),
            sig.params.clone(),
            sig.ret.clone(),
            sig.ret_span,
        );
        self.generics = generics.clone();
        self.ret_ty = Some(ret.clone());
        self.ret_origin = Some((
            ret_span.unwrap_or(f.name.span),
            format!("expected `{ret}` because of this return type"),
        ));
        let first_local = self.prog.defs.len() as u32;
        self.push_scope(f.body.span.end);
        let mut params = Vec::new();
        for (p, ty) in f.params.iter().zip(ptys) {
            let d = self.new_local(&p.name.name, p.name.span, p.span, p.mutable, ty, true);
            if !p.name.name.is_empty() {
                self.scope_insert(d, f.body.span.start);
            }
            params.push(d);
        }
        let mut body = self.check_block(&f.body);
        self.demand_body(&body, &f.body, &ret);
        self.pop_scope();
        let last_local = self.prog.defs.len() as u32;
        self.finalize_body(&mut body);
        let ty = self.prog.defs[def.0 as usize]
            .ty
            .clone()
            .unwrap_or(Ty::Error);
        let _ = ty;
        self.prog.fns.push(HirFn {
            def,
            name: f.name.name.clone(),
            generics,
            params,
            ret: self.finalize_ty(&ret),
            body,
            span,
            locals_start: first_local,
            locals_len: last_local - first_local,
        });
        self.prog.rebuild_indexes();
        self.generics.clear();
        self.ret_ty = None;
    }

    fn check_const(&mut self, def: DefId, c: &ast::ConstDecl, span: Span) {
        self.reset_body();
        self.generics.clear();
        let ty = self.prog.defs[def.0 as usize]
            .ty
            .clone()
            .unwrap_or(Ty::Error);
        self.ret_ty = None;
        let first_local = self.prog.defs.len() as u32;
        self.push_scope(c.value.span.end);
        let mut body = self.check_expr(&c.value);
        self.demand(
            c.value.span,
            &ty,
            &body.ty.clone(),
            Why::origin(c.ty.span, &format!("expected `{ty}` because of this type")),
        );
        self.pop_scope();
        let last_local = self.prog.defs.len() as u32;
        self.finalize_body(&mut body);
        self.prog.consts.push(HirConst {
            def,
            name: c.name.name.clone(),
            ty,
            body,
            span,
            locals_start: first_local,
            locals_len: last_local - first_local,
        });
        self.prog.rebuild_indexes();
    }

    /// The function body block's type must agree with the declared return type.
    fn demand_body(&mut self, body: &HirExpr, block: &ast::Block, ret: &Ty) {
        let span = block.tail.as_ref().map(|t| t.span).unwrap_or_else(|| {
            Span::new(
                block.span.end.saturating_sub(1) as usize,
                block.span.end as usize,
            )
        });
        let why = Why {
            origin: self.ret_origin.clone(),
            ..Why::default()
        };
        self.demand(span, ret, &body.ty.clone(), why);
    }

    /// Zonk all types, report variables that stayed unsolved, run pattern analysis,
    /// and feed the semantic index.
    fn finalize_body(&mut self, body: &mut HirExpr) {
        let mut reported = false;
        {
            let infer = &self.infer;
            let diags = &mut self.diags;
            let index = std::cell::RefCell::new(&mut self.index);
            let erase = |t: &Ty| erase_vars(&infer.zonk(t));
            walk_expr(
                body,
                &mut |e| {
                    let z = infer.zonk(&e.ty);
                    if z.has_var() && !reported && !z.has_error() {
                        reported = true;
                        diags.push(
                            Diagnostic::error("E0310", "type annotations needed")
                                .primary(e.span, format!("cannot infer the type (found `{z}`)"))
                                .help("add a type annotation, e.g. `let x: [int] = [];`"),
                        );
                    }
                    e.ty = erase_vars(&z);
                    if let HirExprKind::Fn(_, targs) = &mut e.kind {
                        for t in targs.iter_mut() {
                            *t = erase(t);
                        }
                    }
                    let mut ix = index.borrow_mut();
                    ix.nodes.push(IndexNode {
                        id: e.id,
                        span: e.span,
                        kind: IndexNodeKind::Expr,
                    });
                    ix.types.insert(e.id, e.ty.clone());
                },
                &mut |p| {
                    p.ty = erase(&p.ty);
                    let mut ix = index.borrow_mut();
                    ix.nodes.push(IndexNode {
                        id: p.id,
                        span: p.span,
                        kind: IndexNodeKind::Pattern,
                    });
                    ix.types.insert(p.id, p.ty.clone());
                },
            );
        }
        let ids: Vec<DefId> = self.locals.keys().copied().collect();
        for id in ids {
            let t = self.finalize_ty(&self.locals[&id].ty.clone());
            let mutable = self.locals[&id].mutable;
            let d = &mut self.prog.defs[id.0 as usize];
            d.ty = Some(t);
            d.mutable = mutable;
        }
        exhaustive::check_body(&self.prog, &mut self.diags, body);
    }

    fn finalize_ty(&self, t: &Ty) -> Ty {
        erase_vars(&self.infer.zonk(t))
    }

    pub(super) fn finish(mut self) -> CheckResult {
        self.check_main();
        self.check_const_cycles();
        self.warn_unused_items();
        self.prog.rebuild_indexes();
        self.index.defs = self.prog.defs.clone();
        crate::diag::sort_and_dedup(&mut self.diags);
        CheckResult {
            hir: self.prog,
            diagnostics: self.diags,
            index: self.index,
        }
    }

    fn check_main(&mut self) {
        match self.values.get("main").copied() {
            Some(def) if self.prog.defs[def.0 as usize].kind == DefKind::Fn => {
                self.prog.main = Some(def);
                if let Some(sig) = self.sigs.get(&def)
                    && (!sig.params.is_empty() || sig.ret != Ty::Unit)
                {
                    let span = self.prog.defs[def.0 as usize].span;
                    self.diags.push(
                        Diagnostic::error("E0209", "`main` has an invalid signature")
                            .primary(
                                span,
                                "`main` must be `fn main()` with no parameters and no return value",
                            )
                            .note(format!(
                                "found `{}`",
                                self.prog.defs[def.0 as usize]
                                    .ty
                                    .clone()
                                    .unwrap_or(Ty::Error)
                            )),
                    );
                }
            }
            Some(def) => {
                let span = self.prog.defs[def.0 as usize].span;
                self.diags.push(
                    Diagnostic::error("E0209", "`main` must be a function")
                        .primary(span, "not a function"),
                );
            }
            None if !self.has_item_errors => {
                let end = self.m.span.end as usize;
                self.diags.push(
                    Diagnostic::error("E0208", "`main` function not found in this program")
                        .primary(
                            Span::point(end),
                            "consider adding `fn main() { ... }` to this file",
                        )
                        .help("every PEBBLE program starts running at `fn main()`"),
                );
            }
            None => {}
        }
    }

    fn check_const_cycles(&mut self) {
        let consts: Vec<DefId> = self.prog.consts.iter().map(|c| c.def).collect();
        let mut reported: HashSet<DefId> = HashSet::new();
        for &start in &consts {
            // DFS looking for a path from `start` back to `start` through constants only.
            let mut stack = vec![start];
            let mut seen: HashSet<DefId> = HashSet::new();
            let mut cyclic = false;
            while let Some(c) = stack.pop() {
                for &n in self.uses.get(&c).into_iter().flatten() {
                    if self.prog.defs[n.0 as usize].kind != DefKind::Const {
                        continue;
                    }
                    if n == start {
                        cyclic = true;
                    } else if seen.insert(n) {
                        stack.push(n);
                    }
                }
            }
            if cyclic && reported.insert(start) {
                let d = &self.prog.defs[start.0 as usize];
                let (name, span) = (d.name.clone(), d.span);
                self.diags.push(
                    Diagnostic::error("E0216", format!("constant `{name}` depends on itself"))
                        .primary(span, "cycle detected when evaluating this constant")
                        .note(
                            "constants are evaluated before `main` runs, so they cannot be cyclic",
                        ),
                );
            }
        }
    }

    /// Dead-code warnings: items unreachable from `main`, and types never mentioned.
    fn warn_unused_items(&mut self) {
        if self.has_item_errors {
            return;
        }
        if let Some(main) = self.prog.main {
            let mut reached: HashSet<DefId> = HashSet::new();
            let mut stack = vec![main];
            while let Some(d) = stack.pop() {
                if reached.insert(d) {
                    stack.extend(self.uses.get(&d).into_iter().flatten().copied());
                }
            }
            for ix in 0..self.m.items.len() {
                let Some(def) = self.item_defs[ix] else {
                    continue;
                };
                let d = &self.prog.defs[def.0 as usize];
                if reached.contains(&def) || d.name.starts_with('_') || d.name.is_empty() {
                    continue;
                }
                let (name, span, kind) = (d.name.clone(), d.span, d.kind);
                match kind {
                    DefKind::Fn => self.diags.push(
                        Diagnostic::warning("W0502", format!("function `{name}` is never used"))
                            .primary(span, "not reachable from `main`")
                            .help("if this is intentional, prefix it with an underscore"),
                    ),
                    DefKind::Const => self.diags.push(
                        Diagnostic::warning("W0507", format!("constant `{name}` is never used"))
                            .primary(span, "never used"),
                    ),
                    _ => {}
                }
            }
        }
        for ix in 0..self.m.items.len() {
            let Some(def) = self.item_defs[ix] else {
                continue;
            };
            let d = &self.prog.defs[def.0 as usize];
            if matches!(d.kind, DefKind::Struct | DefKind::Enum)
                && !self.used_types.contains(&def)
                && !d.name.starts_with('_')
                && !d.name.is_empty()
            {
                let what = if d.kind == DefKind::Struct {
                    "struct"
                } else {
                    "enum"
                };
                let (name, span) = (d.name.clone(), d.span);
                self.diags.push(
                    Diagnostic::warning("W0508", format!("{what} `{name}` is never used"))
                        .primary(span, "never mentioned"),
                );
            }
        }
    }
}
