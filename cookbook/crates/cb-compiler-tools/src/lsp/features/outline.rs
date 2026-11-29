//! The document outline and folding ranges: `textDocument/documentSymbol` (items, with
//! fields and variants as children) and `textDocument/foldingRange` (blocks, struct and enum
//! bodies, block comments and runs of line comments).

use super::walk;
use crate::analysis::source::Span;
use crate::analysis::syntax::CommentKind;
use crate::analysis::syntax::ast::*;
use crate::lsp::snapshot::Snapshot;
use serde_json::{Value, json};

fn symbol(
    s: &Snapshot,
    name: &Ident,
    full: Span,
    kind: u32,
    detail: String,
    children: Vec<Value>,
) -> Value {
    json!({
        "name": if name.name.is_empty() { "<missing>" } else { &name.name },
        "detail": detail,
        "kind": kind,
        "range": s.range(full),
        "selectionRange": s.range(name.span),
        "children": children
    })
}

fn field_symbols(s: &Snapshot, fields: &[FieldDecl]) -> Vec<Value> {
    fields
        .iter()
        .map(|f| {
            symbol(
                s,
                &f.name,
                f.span,
                8,
                f.ty.span.slice(&s.src).to_string(),
                vec![],
            )
        })
        .collect()
}

pub fn document_symbols(s: &Snapshot) -> Value {
    let mut out = Vec::new();
    for item in &s.an.ast.items {
        out.push(match &item.kind {
            ItemKind::Fn(f) => {
                let ret = f
                    .ret
                    .as_ref()
                    .map(|t| format!(" -> {}", t.span.slice(&s.src)))
                    .unwrap_or_default();
                symbol(
                    s,
                    &f.name,
                    item.span,
                    12,
                    format!("({} params){ret}", f.params.len()),
                    vec![],
                )
            }
            ItemKind::Struct(st) => symbol(
                s,
                &st.name,
                item.span,
                23,
                String::new(),
                field_symbols(s, &st.fields),
            ),
            ItemKind::Enum(e) => {
                let vs = e
                    .variants
                    .iter()
                    .map(|v| {
                        let kids = if let VariantKind::Struct(fs) = &v.kind {
                            field_symbols(s, fs)
                        } else {
                            vec![]
                        };
                        symbol(s, &v.name, v.span, 22, String::new(), kids)
                    })
                    .collect();
                symbol(s, &e.name, item.span, 10, String::new(), vs)
            }
            ItemKind::Const(c) => symbol(
                s,
                &c.name,
                item.span,
                14,
                c.ty.span.slice(&s.src).to_string(),
                vec![],
            ),
            ItemKind::Error => continue,
        });
    }
    Value::Array(out)
}

pub fn folding_ranges(s: &Snapshot) -> Value {
    let mut out: Vec<(usize, usize, &'static str)> = Vec::new();
    let line = |o: u32| s.lines.line_of(o as usize);
    let fold =
        |open: u32, close: u32, kind: &'static str, out: &mut Vec<(usize, usize, &'static str)>| {
            let (a, b) = (line(open), line(close));
            if b > a + 1 || (b == a + 1 && kind != "region") {
                out.push((a, b - 1, kind));
            }
        };
    walk(s.an.ast.node(), &mut |n| match n {
        Node::Block(b) => fold(
            b.span.start,
            b.span.end.saturating_sub(1),
            "region",
            &mut out,
        ),
        Node::Item(i) if matches!(i.kind, ItemKind::Struct(_) | ItemKind::Enum(_)) => {
            if let Some(open) = s.src[i.span.start as usize..i.span.end as usize].find('{') {
                fold(
                    (i.span.start as usize + open) as u32,
                    i.span.end.saturating_sub(1),
                    "region",
                    &mut out,
                );
            }
        }
        Node::Expr(e) if matches!(e.kind, ExprKind::Match { .. }) => {
            if let Some(open) = s.src[e.span.start as usize..e.span.end as usize].find('{') {
                fold(
                    (e.span.start as usize + open) as u32,
                    e.span.end.saturating_sub(1),
                    "region",
                    &mut out,
                );
            }
        }
        _ => {}
    });
    // Runs of consecutive line comments, and multi-line block comments.
    let mut run: Option<(usize, usize)> = None;
    for c in &s.an.comments {
        let (a, b) = (
            line(c.span.start),
            line(c.span.end.saturating_sub(1).max(c.span.start)),
        );
        match (c.kind, run) {
            (CommentKind::Block, _) => {
                if b > a {
                    out.push((a, b - 1, "comment"));
                }
            }
            (_, Some((ra, rb))) if a == rb + 1 => run = Some((ra, a)),
            (_, prev) => {
                if let Some((ra, rb)) = prev
                    && rb > ra
                {
                    out.push((ra, rb, "comment"));
                }
                run = Some((a, a));
            }
        }
    }
    if let Some((ra, rb)) = run
        && rb > ra
    {
        out.push((ra, rb, "comment"));
    }
    out.sort();
    out.dedup();
    Value::Array(
        out.into_iter()
            .map(|(a, b, k)| json!({"startLine": a, "endLine": b, "kind": k}))
            .collect(),
    )
}
