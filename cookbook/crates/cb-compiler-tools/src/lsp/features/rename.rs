//! Rename, the careful way. A rename is refused, with a message and never with a broken
//! edit, when the name under the cursor cannot be renamed, when the new name is not a valid
//! identifier (a keyword, `_` and the built-in type names are refused too), or when it clashes
//! with another name (`precheck_clash` names the conflict).
//!
//! `verify_rename` is the safety net: it analyses the renamed text again and requires that no
//! new error appeared and that every use still resolves to the same definition.

use super::{is_ident_char, walk, word_at};
use crate::analysis::sema::index::CompletionKind;
use crate::analysis::sema::{Builtin, DefId, DefInfo, DefKind};
use crate::analysis::source::Span;
use crate::analysis::syntax::ast::*;
use crate::lsp::server::{INVALID_PARAMS, RpcError, RpcResult, rpc_err};
use crate::lsp::snapshot::Snapshot;
use serde_json::{Value, json};
use std::collections::HashSet;

/// Names whose definition span is the identifier itself (tuple-variant fields are named `0`, `1`
/// but their span is the type, which must not be rewritten).
fn renamable(s: &Snapshot, sp: Span, def: crate::analysis::sema::DefId) -> bool {
    sp.slice(&s.src) == s.an.index.def(def).name
}

/// Why `off` cannot be renamed, or the name and definition under it.
fn rename_target(s: &Snapshot, off: usize) -> Result<(Span, DefId), RpcError> {
    if let Some((sp, def)) = s.names.lookup(off) {
        return if renamable(s, sp, def) {
            Ok((sp, def))
        } else {
            Err(rpc_err(
                INVALID_PARAMS,
                "tuple fields are positional and have no name to rename",
            ))
        };
    }
    if let Some((_, w)) = word_at(&s.src, off) {
        if crate::analysis::syntax::token::keyword(w).is_some() {
            return Err(rpc_err(
                INVALID_PARAMS,
                format!("`{w}` is a keyword and cannot be renamed"),
            ));
        }
        if matches!(w, "int" | "bool" | "str") || Builtin::from_name(w).is_some() {
            return Err(rpc_err(
                INVALID_PARAMS,
                format!("`{w}` is built in and cannot be renamed"),
            ));
        }
    }
    Err(rpc_err(INVALID_PARAMS, "nothing to rename here"))
}

/// Reject names the language would not accept as an identifier, with the reason.
fn check_new_name(new: &str) -> Result<(), RpcError> {
    let bad = |m: String| Err(rpc_err(INVALID_PARAMS, m));
    if new.is_empty() {
        return bad("the new name is empty".into());
    }
    if crate::analysis::syntax::token::keyword(new).is_some() {
        return bad(format!("`{new}` is a keyword"));
    }
    if new == "_" {
        return bad("`_` is the wildcard pattern, not a name".into());
    }
    if matches!(new, "int" | "bool" | "str") {
        return bad(format!("`{new}` is a built-in type name"));
    }
    if !valid_identifier(new) {
        return bad(format!("`{new}` is not a valid identifier"));
    }
    Ok(())
}

/// `textDocument/prepareRename`. Standard: the range and placeholder, or an error when the
/// position cannot be renamed (keyword, built-in, literal, nothing). Extension: when the
/// request also carries `newName`, that name is validated too (same checks as `rename`).
pub fn prepare_rename(s: &Snapshot, p: &Value) -> RpcResult {
    let off = s.offset(&p["position"]);
    let (sp, _) = rename_target(s, off)?;
    if let Some(new) = p.get("newName").and_then(Value::as_str) {
        rename_edits(s, off, new)?;
    }
    Ok(json!({"range": s.range(sp), "placeholder": sp.slice(&s.src)}))
}

fn valid_identifier(n: &str) -> bool {
    let mut cs = n.chars();
    cs.next().is_some_and(|c| c == '_' || c.is_alphabetic())
        && cs.all(is_ident_char)
        && n != "_"
        && crate::analysis::syntax::token::keyword(n).is_none()
}

/// Spans where a struct pattern writes a field and its binding with one name (`Point { x }`).
fn shorthand_spans(s: &Snapshot) -> HashSet<Span> {
    let mut out = HashSet::new();
    walk(s.an.ast.node(), &mut |n| {
        if let Node::FieldPat(f) = n
            && f.pat.span == f.name.span
        {
            out.insert(f.name.span);
        }
    });
    out
}

fn line_of(s: &Snapshot, sp: Span) -> usize {
    s.lines.line_of(sp.start as usize) + 1
}

/// The cheap, precise clash checks (so the message names the actual conflict).
/// The post-condition check in [`verify_rename`] is what guarantees safety.
fn precheck_clash(s: &Snapshot, def: DefId, new: &str) -> Result<(), RpcError> {
    let d = s.an.index.def(def);
    let clash = |m: String| Err(rpc_err(INVALID_PARAMS, m));
    match d.kind {
        DefKind::Fn | DefKind::Struct | DefKind::Enum | DefKind::Const => {
            if let Some(o) = s.an.index.defs.iter().find(|o| {
                o.id != d.id
                    && o.name == new
                    && matches!(
                        o.kind,
                        DefKind::Fn | DefKind::Struct | DefKind::Enum | DefKind::Const
                    )
            }) {
                return clash(format!(
                    "`{new}` already names another item (line {})",
                    line_of(s, o.span)
                ));
            }
            if d.kind == DefKind::Fn && Builtin::from_name(new).is_some() {
                return clash(format!(
                    "`{new}` would shadow the built-in function `{new}`"
                ));
            }
        }
        DefKind::Field | DefKind::Variant => {
            if let Some(o) =
                s.an.index.defs.iter().find(|o| {
                    o.id != d.id && o.kind == d.kind && o.parent == d.parent && o.name == new
                })
            {
                let owner = d
                    .parent
                    .map(|p| s.an.index.def(p).name.clone())
                    .unwrap_or_default();
                return clash(format!(
                    "`{owner}` already has a {} named `{new}` (line {})",
                    if d.kind == DefKind::Field {
                        "field"
                    } else {
                        "variant"
                    },
                    line_of(s, o.span)
                ));
            }
        }
        DefKind::Local | DefKind::Param => {
            // Another local or parameter with the new name visible where this one is declared
            // or used: the rename would shadow it or be shadowed by it.
            let others: Vec<&DefInfo> =
                s.an.index
                    .defs
                    .iter()
                    .filter(|o| {
                        o.id != d.id
                            && o.name == new
                            && matches!(o.kind, DefKind::Local | DefKind::Param)
                    })
                    .collect();
            if !others.is_empty() {
                for site in s.an.index.references(def, true) {
                    let hit = s
                        .an
                        .index
                        .completions_at(site.start as usize)
                        .into_iter()
                        .any(|c| {
                            c.label == new
                                && matches!(c.kind, CompletionKind::Local | CompletionKind::Param)
                        });
                    if hit {
                        let o = others
                            .iter()
                            .min_by_key(|o| (o.span.start as i64 - site.start as i64).abs())
                            .map(|o| line_of(s, o.span))
                            .unwrap_or(0);
                        return clash(format!(
                            "`{new}` is already a local or parameter in scope (declared on line {o}); the rename would shadow it or be shadowed"
                        ));
                    }
                }
            }
        }
        DefKind::TypeParam => {}
    }
    Ok(())
}

/// Apply `(span, text)` edits to `src` (non-overlapping, any order).
fn apply(src: &str, edits: &[(Span, String)]) -> String {
    let mut sorted: Vec<&(Span, String)> = edits.iter().collect();
    sorted.sort_by_key(|e| e.0.start);
    let mut out = String::with_capacity(src.len());
    let mut at = 0usize;
    for (sp, text) in sorted {
        out.push_str(&src[at..sp.start as usize]);
        out.push_str(text);
        at = sp.end as usize;
    }
    out.push_str(&src[at..]);
    out
}

/// The safety net: re-analyse the renamed text and require that every use of a name still
/// resolves to the same definition and that no new error appeared. Name-resolution rules
/// (shadowing, namespaces, built-ins) are the compiler's, so the check cannot disagree with it.
fn verify_rename(s: &Snapshot, edits: &[(Span, String)], new: &str) -> Result<(), RpcError> {
    let text = apply(&s.src, edits);
    let an2 = crate::analysis::analyze(&text);
    let errors =
        |a: &crate::analysis::Analysis| a.diagnostics.iter().filter(|d| d.is_error()).count();
    let refuse = |why: String| {
        Err(rpc_err(
            INVALID_PARAMS,
            format!("renaming to `{new}` would change the program: {why}"),
        ))
    };
    if errors(&an2) > errors(&s.an) {
        let msg = an2
            .diagnostics
            .iter()
            .find(|d| d.is_error())
            .map(|d| d.message.clone())
            .unwrap_or_default();
        return refuse(format!("it introduces an error ({msg})"));
    }
    let key = |a: &crate::analysis::Analysis| {
        let mut v: Vec<(u32, u32, u32)> = a
            .index
            .use_sites()
            .iter()
            .map(|(sp, d)| (sp.start, sp.end, d.0))
            .collect();
        v.sort();
        v
    };
    let (before, after) = (key(&s.an), key(&an2));
    if s.an.index.defs.len() != an2.index.defs.len() || before.len() != after.len() {
        return refuse(
            "the set of resolved names differs (a built-in or another item would be captured)"
                .into(),
        );
    }
    for (b, a) in before.iter().zip(&after) {
        if b.2 != a.2 {
            let at = s.lines.line_col_utf16(&s.src, b.0 as usize);
            return refuse(format!(
                "the name at line {}, column {} would refer to a different definition",
                at.line + 1,
                at.col + 1
            ));
        }
    }
    Ok(())
}

/// All edits for renaming the symbol at `off` to `new`, or why not.
fn rename_edits(s: &Snapshot, off: usize, new: &str) -> Result<Vec<(Span, String)>, RpcError> {
    check_new_name(new)?;
    let (_, def) = rename_target(s, off)?;
    let d = s.an.index.def(def);
    if d.name == new {
        return Ok(vec![]);
    }
    precheck_clash(s, def, new)?;
    let shorthand = shorthand_spans(s);
    let edits: Vec<(Span, String)> =
        s.an.index
            .references(def, true)
            .into_iter()
            .map(|sp| {
                if !shorthand.contains(&sp) {
                    return (sp, new.to_string());
                }
                // `Point { x }` names a field and a binding at once: keep the other meaning intact.
                let start = sp.start as usize;
                let mut_prefix = s.src[..start].ends_with("mut ");
                let full = Span::new(if mut_prefix { start - 4 } else { start }, sp.end as usize);
                let old = sp.slice(&s.src);
                let m = if mut_prefix { "mut " } else { "" };
                let text = if d.kind == DefKind::Field {
                    format!("{new}: {m}{old}")
                } else {
                    format!("{old}: {m}{new}")
                };
                (full, text)
            })
            .collect();
    verify_rename(s, &edits, new)?;
    Ok(edits)
}

pub fn rename(s: &Snapshot, p: &Value) -> RpcResult {
    let off = s.offset(&p["position"]);
    let new = p.get("newName").and_then(Value::as_str).unwrap_or("");
    let edits = rename_edits(s, off, new)?;
    let edits: Vec<Value> = edits
        .into_iter()
        .map(|(sp, t)| s.text_edit(sp, &t))
        .collect();
    Ok(json!({"changes": {s.uri.clone(): edits}}))
}

#[cfg(test)]
mod tests {
    use super::check_new_name;

    #[test]
    fn new_names_must_be_identifiers_the_language_accepts() {
        for ok in ["x", "_tmp", "snake_case2", "ünïcode"] {
            assert!(check_new_name(ok).is_ok(), "{ok} should be accepted");
        }
        for (bad, why) in [
            ("", "empty"),
            ("fn", "keyword"),
            ("_", "wildcard"),
            ("int", "built-in type"),
            ("2x", "not a valid identifier"),
            ("a-b", "not a valid identifier"),
        ] {
            let err = check_new_name(bad).expect_err(bad);
            assert!(err.message.contains(why), "{bad}: {}", err.message);
        }
    }
}
