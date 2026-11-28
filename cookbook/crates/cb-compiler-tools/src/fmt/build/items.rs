//! Items, blocks, statements and patterns: everything above the expression level.
//!
//! A block that holds only a tail expression may stay on one line (`inline_ok`), but only
//! when no comment sits inside it.

use super::expr::hugs;
use super::strings::{field_pat_str, generics, pat_str, path_str, ty_str, variant_str};
use super::{Builder, Stmtish, delimited, with_comma};
use crate::analysis::syntax::ast::*;
use crate::fmt::INDENT;
use crate::fmt::doc::*;

impl Builder<'_> {
    pub(super) fn item(&mut self, i: &Item) -> Doc {
        match &i.kind {
            ItemKind::Fn(f) => {
                let close = f.body.span.start as usize;
                let (params, _) = self.each(
                    &f.params,
                    |p| p.span,
                    close,
                    false,
                    &Self::no_force,
                    |b, p, last| with_comma(text(b.param(p)), last, false),
                );
                let mut head = vec![
                    text(format!("fn {}{}", f.name.name, generics(&f.generics))),
                    delimited("(", ")", params, true),
                ];
                if let Some(r) = &f.ret {
                    head.push(text(format!(" -> {}", ty_str(r))));
                }
                head.push(text(" "));
                head.push(self.block(&f.body, false));
                concat(head)
            }
            ItemKind::Struct(s) => {
                let close = i.span.end as usize;
                let (fields, last) = self.each(
                    &s.fields,
                    |f| f.span,
                    close,
                    true,
                    &Self::no_force,
                    |_, f, last| {
                        with_comma(
                            text(format!("{}: {}", f.name.name, ty_str(&f.ty))),
                            last,
                            false,
                        )
                    },
                );
                let mut fields = fields;
                fields.extend(self.dangling(close, last, true));
                concat(vec![
                    text(format!("struct {}{} ", s.name.name, generics(&s.generics))),
                    delimited("{", "}", fields, false),
                ])
            }
            ItemKind::Enum(e) => {
                let close = i.span.end as usize;
                let (vs, last) = self.each(
                    &e.variants,
                    |v| v.span,
                    close,
                    true,
                    &Self::no_force,
                    |_, v, last| with_comma(text(variant_str(v)), last, false),
                );
                let mut vs = vs;
                vs.extend(self.dangling(close, last, true));
                concat(vec![
                    text(format!("enum {}{} ", e.name.name, generics(&e.generics))),
                    delimited("{", "}", vs, false),
                ])
            }
            ItemKind::Const(c) => {
                let v = self.expr(&c.value);
                concat(vec![
                    text(format!("const {}: {} =", c.name.name, ty_str(&c.ty))),
                    self.after_eq(&c.value, v),
                    text(";"),
                ])
            }
            ItemKind::Error => text(i.span.slice(self.src)),
        }
    }

    fn param(&self, p: &Param) -> String {
        format!(
            "{}{}: {}",
            if p.mutable { "mut " } else { "" },
            p.name.name,
            ty_str(&p.ty)
        )
    }

    /// ` <value>` on the same line when it can break itself, else break after `=` if too wide.
    pub(super) fn after_eq(&self, e: &Expr, v: Doc) -> Doc {
        if hugs(e) {
            concat(vec![text(" "), v])
        } else {
            group(nest(INDENT, concat(vec![Doc::Line, v])))
        }
    }

    // ------------------------------------------------------------ blocks

    pub(super) fn block(&mut self, b: &Block, inline_ok: bool) -> Doc {
        let close = (b.span.end as usize).saturating_sub(1);
        let open = b.span.start as usize;
        if inline_ok && b.stmts.is_empty() && b.tail.is_some() && !self.has_comments_in(open, close)
        {
            // A comment from outside the block may still get flushed while building the
            // tail; that must not decide the layout (it would differ on the next run),
            // so build the tail on a scratch cursor and fall back if it consumed any.
            let saved = self.cur;
            let tail = b.tail.as_ref().map(|t| self.expr(t)).unwrap_or(Doc::Nil);
            if self.cur == saved {
                return group(concat(vec![
                    text("{"),
                    nest(INDENT, concat(vec![Doc::Line, tail])),
                    Doc::Line,
                    text("}"),
                ]));
            }
            self.cur = saved;
        }
        let mut elems: Vec<Stmtish> = b.stmts.iter().map(Stmtish::Stmt).collect();
        if let Some(t) = &b.tail {
            elems.push(Stmtish::Tail(t));
        }
        let span = |s: &Stmtish| match s {
            Stmtish::Stmt(s) => s.span,
            Stmtish::Tail(e) => e.span,
        };
        let (mut docs, last) =
            self.each(
                &elems,
                span,
                close,
                true,
                &Self::no_force,
                |bd, s, _| match s {
                    Stmtish::Stmt(s) => bd.stmt(s),
                    Stmtish::Tail(e) => bd.expr(e),
                },
            );
        docs.extend(self.dangling(close, last, true));
        if docs.is_empty() {
            return text("{}");
        }
        concat(vec![
            text("{"),
            nest(
                INDENT,
                concat(vec![Doc::HardLine, join(&Doc::HardLine, docs)]),
            ),
            Doc::HardLine,
            text("}"),
        ])
    }

    fn stmt(&mut self, s: &Stmt) -> Doc {
        match &s.kind {
            StmtKind::Let { pat, ty, init } => {
                let mut parts = vec![text(format!("let {}", self.pat(pat)))];
                if let Some(t) = ty {
                    parts.push(text(format!(": {}", ty_str(t))));
                }
                if let Some(e) = init {
                    let v = self.expr(e);
                    parts.push(text(" ="));
                    parts.push(self.after_eq(e, v));
                }
                parts.push(text(";"));
                concat(parts)
            }
            StmtKind::Expr { expr, semi } => {
                let d = self.expr(expr);
                if *semi { concat(vec![d, text(";")]) } else { d }
            }
            StmtKind::Error => text(s.span.slice(self.src)),
        }
    }

    // ------------------------------------------------------------ patterns

    /// Patterns are printed as strings; literals come from the source to keep `1_000` and escapes.
    pub(super) fn pat(&self, p: &Pattern) -> String {
        match &p.kind {
            PatKind::Lit(Lit::Unit) => "()".into(),
            PatKind::Lit(_) => p.span.slice(self.src).to_string(),
            PatKind::Tuple(ps) => {
                let inner: Vec<String> = ps.iter().map(|p| self.pat(p)).collect();
                if inner.len() == 1 {
                    format!("({},)", inner[0])
                } else {
                    format!("({})", inner.join(", "))
                }
            }
            PatKind::Or(alts) => alts
                .iter()
                .map(|a| {
                    if matches!(a.kind, PatKind::Or(_)) {
                        format!("({})", self.pat(a))
                    } else {
                        self.pat(a)
                    }
                })
                .collect::<Vec<_>>()
                .join(" | "),
            PatKind::Adt { path, fields } => match fields {
                PatFields::Unit => path_str(path),
                PatFields::Tuple(ps) => format!(
                    "{}({})",
                    path_str(path),
                    ps.iter()
                        .map(|p| self.pat(p))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                PatFields::Struct { fields, rest } => {
                    let mut parts: Vec<String> = fields.iter().map(|f| self.field_pat(f)).collect();
                    if *rest {
                        parts.push("..".into());
                    }
                    if parts.is_empty() {
                        format!("{} {{}}", path_str(path))
                    } else {
                        format!("{} {{ {} }}", path_str(path), parts.join(", "))
                    }
                }
            },
            _ => pat_str(p),
        }
    }

    fn field_pat(&self, f: &FieldPat) -> String {
        match &f.pat.kind {
            PatKind::Binding { .. } if f.pat.span == f.name.span => field_pat_str(f),
            _ => format!("{}: {}", f.name.name, self.pat(&f.pat)),
        }
    }
}
