//! Hover, go to definition and find references.
//!
//! All three start with one question: which definition does the name under the cursor point
//! to? Hover then shows that definition's signature as a Markdown code block, with its doc
//! comment below a rule, and the instantiated type when a generic function is used. On a
//! built-in it shows the built-in's signature; on any other expression, just its type.

use super::{builtin_info, signature, word_at};
use crate::analysis::sema::DefKind;
use crate::docs;
use crate::lsp::snapshot::Snapshot;
use serde_json::{Value, json};

fn markdown(code: &str, doc: Option<String>) -> Value {
    let mut v = format!("```pebble\n{code}\n```");
    if let Some(d) = doc {
        v.push_str("\n\n---\n\n");
        v.push_str(&d);
    }
    json!({"kind": "markdown", "value": v})
}

pub fn hover(s: &Snapshot, p: &Value) -> Value {
    let off = s.offset(&p["position"]);
    if let Some((sp, def)) = s.names.lookup(off) {
        let d = s.an.index.def(def);
        let doc = docs::doc_comment(&s.src, &s.an.comments, d.full_span.start as usize);
        let mut value = markdown(&signature(s, d), doc);
        if d.kind == DefKind::Fn
            && let Some(t) = s.an.index.type_at(off)
            && Some(t.to_string()) != d.ty.as_ref().map(|t| t.to_string())
            && !t.has_error()
        {
            // The use site's instantiated type (generics solved by inference).
            value["value"] = json!(format!(
                "{}\n\nhere: `{t}`",
                value["value"].as_str().unwrap_or("")
            ));
        }
        return json!({"contents": value, "range": s.range(sp)});
    }
    if let Some((sp, w)) = word_at(&s.src, off)
        && let Some((sig, _, doc)) = builtin_info(w)
    {
        return json!({"contents": markdown(&format!("fn {sig}"), Some(format!("built-in: {doc}"))), "range": s.range(sp)});
    }
    match (s.an.index.node_at(off), s.an.index.type_at(off)) {
        (Some(n), Some(t)) if !t.has_error() => {
            json!({"contents": markdown(&t.to_string(), None), "range": s.range(n.span)})
        }
        _ => Value::Null,
    }
}

pub fn definition(s: &Snapshot, p: &Value) -> Value {
    let off = s.offset(&p["position"]);
    match s.names.lookup(off) {
        Some((_, def)) if !s.an.index.def(def).span.is_empty() => {
            s.location(s.an.index.def(def).span)
        }
        _ => Value::Null,
    }
}

pub fn references(s: &Snapshot, p: &Value) -> Value {
    let off = s.offset(&p["position"]);
    let include = p
        .get("context")
        .and_then(|c| c.get("includeDeclaration"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    match s.names.lookup(off) {
        Some((_, def)) => Value::Array(
            s.an.index
                .references(def, include)
                .into_iter()
                .map(|sp| s.location(sp))
                .collect(),
        ),
        None => Value::Null,
    }
}
