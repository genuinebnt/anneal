//! Scopes and locals: the stack of block scopes, and the table of every local variable.
//!
//! `pop_scope` is where unused-variable and unused-`mut` warnings come from: by the time a scope
//! closes, every use of its locals has been seen.

use super::{Checker, LocalInfo, Scope};
use crate::diag::{Applicability, Diagnostic};
use crate::sema::hir::*;
use crate::sema::types::*;
use crate::source::Span;

impl Checker<'_> {
    pub(super) fn push_scope(&mut self, end: u32) {
        self.scopes.push(Scope {
            names: Vec::new(),
            end,
        });
    }

    /// Leave a scope, emitting unused-variable and unused-`mut` warnings.
    pub(super) fn pop_scope(&mut self) {
        let Some(scope) = self.scopes.pop() else {
            return;
        };
        for (name, def) in &scope.names {
            let Some(l) = self.locals.get(def) else {
                continue;
            };
            if name.starts_with('_') || self.infer.shallow(&l.ty).is_error() {
                continue;
            }
            if !l.used {
                let what = if l.is_param { "parameter" } else { "variable" };
                self.diags.push(
                    Diagnostic::warning("W0501", format!("unused {what}: `{name}`"))
                        .primary(l.name_span, format!("this {what} is never read"))
                        .suggest(
                            format!(
                                "if this is intentional, prefix it with an underscore: `_{name}`"
                            ),
                            l.name_span,
                            format!("_{name}"),
                            Applicability::MaybeIncorrect,
                        ),
                );
            } else if l.mutable && !l.mutated {
                let mut d = Diagnostic::warning(
                    "W0506",
                    format!("variable `{name}` does not need to be mutable"),
                )
                .primary(l.decl_span, "declared `mut` but never mutated");
                let mut_span = Span::new(l.decl_span.start as usize, l.name_span.start as usize);
                if !mut_span.is_empty() {
                    d = d.suggest(
                        "remove this `mut`",
                        mut_span,
                        "",
                        Applicability::MachineApplicable,
                    );
                }
                self.diags.push(d);
            }
        }
    }

    pub(in crate::sema) fn new_local(
        &mut self,
        name: &str,
        name_span: Span,
        decl_span: Span,
        mutable: bool,
        ty: Ty,
        is_param: bool,
    ) -> DefId {
        let kind = if is_param {
            DefKind::Param
        } else {
            DefKind::Local
        };
        let def = self.new_def(name, kind, name_span, decl_span, None, Some(ty.clone()));
        self.locals.insert(
            def,
            LocalInfo {
                name: name.to_string(),
                ty,
                mutable,
                used: false,
                mutated: false,
                is_param,
                name_span,
                decl_span,
            },
        );
        def
    }

    /// Make a local visible in the innermost scope from offset `vis_from` on.
    pub(super) fn scope_insert(&mut self, def: DefId, vis_from: u32) {
        let (name, name_span) = {
            let l = &self.locals[&def];
            (l.name.clone(), l.name_span)
        };
        if self.opts.warn_shadow
            && !name.starts_with('_')
            && let Some(prev) = self.lookup_local(&name)
        {
            let prev_span = self.locals[&prev].name_span;
            self.diags.push(
                Diagnostic::warning("W0505", format!("`{name}` shadows an earlier variable"))
                    .primary(name_span, "this binding shadows")
                    .secondary(prev_span, "the shadowed binding"),
            );
        }
        let end = match self.scopes.last_mut() {
            Some(s) => {
                s.names.push((name, def));
                s.end
            }
            None => return,
        };
        self.index.visibility.push((def, vis_from, end));
    }

    pub(super) fn lookup_local(&self, name: &str) -> Option<DefId> {
        self.scopes.iter().rev().find_map(|s| {
            s.names
                .iter()
                .rev()
                .find(|(n, _)| n == name)
                .map(|(_, d)| *d)
        })
    }

    pub(super) fn visible_local_names(&self) -> Vec<&str> {
        self.scopes
            .iter()
            .flat_map(|s| s.names.iter().map(|(n, _)| n.as_str()))
            .collect()
    }
}
