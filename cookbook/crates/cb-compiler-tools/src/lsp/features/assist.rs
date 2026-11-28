//! Help while typing: signature help (which parameter the cursor is on), code actions (the
//! compiler's suggestions as quick fixes, preferred when machine-applicable) and inlay hints
//! (the inferred type after a `let` without an annotation, parameter names before arguments).

use super::{builtin_info, walk};
use crate::analysis::diag::Applicability;
use crate::analysis::source::Span;
use crate::analysis::syntax::ast::*;
use crate::analysis::syntax::{TokenKind, lex};
use crate::docs;
use crate::lsp::server::diagnostic_json;
use crate::lsp::snapshot::Snapshot;
use serde_json::{Value, json};

fn call_signature(s: &Snapshot, callee: &Expr) -> Option<(String, Vec<String>, Option<String>)> {
    let ExprKind::Path(path) = &callee.kind else {
        return None;
    };
    let name = path.segments.last()?;
    if let Some((_, def)) = s.names.lookup(name.span.start as usize) {
        let d = s.an.index.def(def);
        for item in &s.an.ast.items {
            if let ItemKind::Fn(f) = &item.kind
                && f.name.span == d.span
            {
                let params: Vec<String> = f
                    .params
                    .iter()
                    .map(|p| format!("{}: {}", p.name.name, p.ty.span.slice(&s.src)))
                    .collect();
                let ret = f
                    .ret
                    .as_ref()
                    .map(|t| format!(" -> {}", t.span.slice(&s.src)))
                    .unwrap_or_default();
                let label = format!("fn {}({}){ret}", f.name.name, params.join(", "));
                return Some((
                    label,
                    params,
                    docs::doc_comment(&s.src, &s.an.comments, item.span.start as usize),
                ));
            }
        }
        return None;
    }
    let (sig, params, doc) = builtin_info(&name.name)?;
    Some((
        format!("fn {sig}"),
        params.iter().map(|p| p.to_string()).collect(),
        Some(doc.to_string()),
    ))
}

/// Commas at nesting depth 0 between `open` (a `(`) and `offset`.
fn active_parameter(s: &Snapshot, open: usize, offset: usize) -> usize {
    let (toks, _, _) = lex(&s.src);
    let mut depth = 0i32;
    let mut commas = 0;
    for t in toks
        .iter()
        .filter(|t| t.span.start as usize > open && (t.span.end as usize) <= offset)
    {
        match t.kind {
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => depth -= 1,
            TokenKind::Comma if depth == 0 => commas += 1,
            _ => {}
        }
    }
    commas
}

pub fn signature_help(s: &Snapshot, p: &Value) -> Value {
    let off = s.offset(&p["position"]);
    let mut best: Option<(&Expr, usize)> = None; // innermost call whose argument list holds `offset`
    walk(s.an.ast.node(), &mut |n| {
        if let Node::Expr(e) = n
            && let ExprKind::Call { callee, .. } = &e.kind
            && e.span.start as usize <= off
            && off <= e.span.end as usize
        {
            let open = s.src[callee.span.end as usize..]
                .find('(')
                .map(|i| i + callee.span.end as usize);
            if let Some(open) = open
                && open < off
                && best.is_none_or(|(b, _)| e.span.len() < b.span.len())
            {
                best = Some((e, open));
            }
        }
    });
    let Some((call, open)) = best else {
        return Value::Null;
    };
    let ExprKind::Call { callee, .. } = &call.kind else {
        return Value::Null;
    };
    let Some((label, params, doc)) = call_signature(s, callee) else {
        return Value::Null;
    };
    let mut sig = json!({"label": label, "parameters": params.iter().map(|p| json!({"label": p})).collect::<Vec<_>>()});
    if let Some(d) = doc {
        sig["documentation"] = json!({"kind": "markdown", "value": d});
    }
    let active = active_parameter(s, open, off).min(params.len().saturating_sub(1));
    json!({"signatures": [sig], "activeSignature": 0, "activeParameter": active})
}

// ---------------------------------------------------------------- code actions

pub fn code_actions(s: &Snapshot, p: &Value) -> Value {
    let want = s.span_of_range(&p["range"]);
    let mut actions = Vec::new();
    for d in &s.an.diagnostics {
        let Some(sp) = d.primary_span() else { continue };
        if sp.end < want.start || sp.start > want.end {
            continue;
        }
        for sug in &d.suggestions {
            let edits: Vec<Value> = sug
                .edits
                .iter()
                .map(|e| s.text_edit(e.span, &e.replacement))
                .collect();
            actions.push(json!({
                "title": sug.message,
                "kind": "quickfix",
                "diagnostics": [diagnostic_json(s, d)],
                "isPreferred": sug.applicability == Applicability::MachineApplicable,
                "edit": {"changes": {s.uri.clone(): edits}}
            }));
        }
    }
    Value::Array(actions)
}

// ---------------------------------------------------------------- inlay hints

pub fn inlay_hints(s: &Snapshot, p: &Value) -> Value {
    let want = if p.get("range").is_some() {
        s.span_of_range(&p["range"])
    } else {
        Span::new(0, s.src.len())
    };
    let mut hints = Vec::new();
    let inside = |at: u32| want.start <= at && at <= want.end;
    walk(s.an.ast.node(), &mut |n| match n {
        Node::Stmt(st) => {
            if let StmtKind::Let {
                pat,
                ty: None,
                init: Some(_),
            } = &st.kind
                && let PatKind::Binding { name, .. } = &pat.kind
                && inside(name.span.end)
                && let Some((_, def)) = s.names.lookup(name.span.start as usize)
                && let Some(t) =
                    s.an.index
                        .def(def)
                        .ty
                        .as_ref()
                        .filter(|t| !t.has_error() && !t.has_var())
            {
                hints.push(json!({"position": s.position(name.span.end as usize), "label": format!(": {t}"), "kind": 1, "paddingLeft": false}));
            }
        }
        Node::Expr(e) => {
            if let ExprKind::Call { callee, args } = &e.kind
                && let Some((_, params, _)) = call_signature(s, callee)
            {
                for (arg, param) in args.iter().zip(&params) {
                    let pname = param.split(':').next().unwrap_or("").trim();
                    let same = matches!(&arg.kind, ExprKind::Path(p) if p.segments.len() == 1 && p.segments[0].name == pname);
                    if !same && !pname.is_empty() && params.len() > 1 && inside(arg.span.start) {
                        hints.push(json!({"position": s.position(arg.span.start as usize), "label": format!("{pname}:"), "kind": 2, "paddingRight": true}));
                    }
                }
            }
        }
        _ => {}
    });
    Value::Array(hints)
}
