//! Language features over real programs, driven in-process: completion, hover types against
//! the typed HIR, rename that keeps the program's behaviour, formatting edits and quick fixes.

mod common;
use common::client::*;
use common::*;
use pebble_tools::analysis::source::LineIndex;
use pebble_tools::lsp::SyncKind;
use serde_json::{Value, json};

const URI: &str = "file:///t.peb";

fn run_output(text: &str) -> Option<String> {
    let an = pebble_tools::analysis::analyze(text);
    if an.has_errors() {
        return None;
    }
    let mut out = Vec::new();
    let res = pebble_tools::analysis::interp::run(&an.hir, &mut out);
    Some(format!(
        "{}{}",
        String::from_utf8_lossy(&out),
        res.err().map(|e| e.to_string()).unwrap_or_default()
    ))
}

fn pos_of(text: &str, offset: usize) -> Value {
    let lc = LineIndex::new(text).line_col_utf16(text, offset);
    json!({"line": lc.line, "character": lc.col})
}

fn offset_of(text: &str, pos: &Value) -> usize {
    LineIndex::new(text)
        .offset_from_utf16(
            text,
            pos["line"].as_u64().unwrap() as usize,
            pos["character"].as_u64().unwrap() as usize,
        )
        .unwrap_or(text.len())
}

fn apply_text_edits(text: &str, edits: &Value) -> String {
    let mut es: Vec<(usize, usize, String)> = edits
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                offset_of(text, &e["range"]["start"]),
                offset_of(text, &e["range"]["end"]),
                e["newText"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    es.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = text.to_string();
    for (a, b, t) in es {
        out.replace_range(a..b, &t);
    }
    out
}

#[test]
fn completion_after_double_colon_dot_and_in_scope() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        let src = "enum Shape { Circle(int), Square(int) }\nstruct P { x: int, name: str }\nfn main() {\n    let s = Shape::Circle(1);\n    let p = P { x: 1, name: \"a\" };\n    let q = Shape::;\n    p.\n    let xs = [1];\n    xs.\n}\n";
        c.open(URI, src);
        let labels = |c: &mut Client, l: usize, ch: usize| -> Vec<String> {
            let r = c.result("textDocument/completion", c.at(URI, l, ch));
            r["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| i["label"].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(labels(&mut c, 5, 19), ["Circle", "Square"]);
        let m = labels(&mut c, 6, 6);
        assert!(
            m.contains(&"name".to_string()) && m.contains(&"x".to_string()),
            "{m:?}"
        );
        let m = labels(&mut c, 8, 7);
        assert!(
            m.contains(&"push".to_string()) && m.contains(&"len".to_string()),
            "{m:?}"
        );
        let g = labels(&mut c, 7, 4);
        assert!(
            g.contains(&"p".to_string())
                && g.contains(&"fn".to_string())
                && g.contains(&"println".to_string()),
            "{g:?}"
        );
        let r = c.result(
            "completionItem/resolve",
            json!({"label": "println", "data": {"uri": URI, "label": "println"}}),
        );
        assert!(
            r["documentation"]["value"]
                .as_str()
                .unwrap()
                .contains("newline")
        );
    });
}

#[test]
fn completion_at_random_offsets_only_returns_visible_names() {
    big_stack(|| {
        let mut checked = 0;
        for (path, src) in corpus()
            .into_iter()
            .filter(|(p, _)| p.to_string_lossy().contains("examples"))
            .take(8)
        {
            let mut c = Client::started(SyncKind::Incremental);
            c.open(URI, &src);
            let an = pebble_tools::analysis::analyze(&src);
            let mut allowed: std::collections::HashSet<String> =
                an.index.defs.iter().map(|d| d.name.clone()).collect();
            allowed.extend(
                [
                    "print", "println", "assert", "panic", "to_str", "len", "push", "pop", "chars",
                ]
                .map(String::from),
            );
            allowed.extend(
                [
                    "fn", "struct", "enum", "const", "let", "mut", "if", "else", "match", "while",
                    "loop", "break", "return", "continue",
                ]
                .map(String::from),
            );
            let mut rng = Rng::new(src.len() as u64);
            for _ in 0..100 {
                let mut off = rng.below(src.len() + 1);
                while !src.is_char_boundary(off) {
                    off -= 1;
                }
                let r = c.result(
                    "textDocument/completion",
                    json!({"textDocument": {"uri": URI}, "position": pos_of(&src, off)}),
                );
                for it in r["items"].as_array().unwrap() {
                    let label = it["label"].as_str().unwrap();
                    let base = label.rsplit("::").next().unwrap();
                    assert!(
                        allowed.contains(base) || base.chars().all(|c| c.is_ascii_digit()),
                        "{}: unknown completion `{label}` at {off}",
                        path.display()
                    );
                    if it["kind"] == 6 {
                        assert!(
                            an.index.defs.iter().any(|d| d.name == label
                                && matches!(
                                    d.kind,
                                    pebble_tools::analysis::sema::DefKind::Local
                                        | pebble_tools::analysis::sema::DefKind::Param
                                )
                                && (d.span.start as usize) <= off),
                            "{}: `{label}` is not a local declared before offset {off}",
                            path.display()
                        );
                    }
                    checked += 1;
                }
            }
        }
        assert!(checked > 1000);
    });
}

#[test]
fn hover_types_match_dump_hir() {
    big_stack(|| {
        let mut compared = 0;
        for path in peb_files("tests/run").into_iter().take(30) {
            let src = std::fs::read_to_string(&path).unwrap();
            let an = pebble_tools::analysis::analyze(&src);
            if an.has_errors() {
                continue;
            }
            // Pull (start, end, primitive type) triples out of the HIR's Debug dump.
            let dump: String = an.hir.fns.iter().map(|f| format!("{f:#?}")).collect();
            let lines: Vec<&str> = dump.lines().map(str::trim).collect();
            let mut nodes: Vec<(usize, usize, &str)> = Vec::new();
            for i in 0..lines.len().saturating_sub(6) {
                if lines[i] == "span: Span {"
                    && let (Some(a), Some(b)) = (
                        lines[i + 1].strip_prefix("start: "),
                        lines[i + 2].strip_prefix("end: "),
                    )
                    && let Some(ty) = lines[i + 4].strip_prefix("ty: ")
                {
                    let ty = match ty.trim_end_matches(',') {
                        "Int" => "int",
                        "Bool" => "bool",
                        "Str" => "str",
                        _ => continue,
                    };
                    nodes.push((
                        a.trim_end_matches(',').parse().unwrap(),
                        b.trim_end_matches(',').parse().unwrap(),
                        ty,
                    ));
                }
            }
            let mut c = Client::started(SyncKind::Incremental);
            c.open(URI, &src);
            for (start, end, ty) in nodes {
                let Some(n) = an.index.node_at(start) else {
                    continue;
                };
                if n.span.start as usize != start || n.span.end as usize != end {
                    continue; // another node starts here (e.g. a parenthesis the HIR drops)
                }
                let r = c.result(
                    "textDocument/hover",
                    json!({"textDocument": {"uri": URI}, "position": pos_of(&src, start)}),
                );
                let text = r["contents"]["value"].as_str().unwrap_or("");
                let body = text
                    .trim_start_matches("```pebble\n")
                    .split("\n```")
                    .next()
                    .unwrap_or("");
                assert!(
                    body == ty || body.ends_with(&format!(": {ty}")) || body.starts_with("fn "),
                    "{}: hover at {start} says `{body}`, HIR says `{ty}`",
                    path.display()
                );
                compared += 1;
            }
        }
        assert!(compared > 200, "only {compared} hovers compared");
    });
}

#[test]
fn rename_updates_every_reference_and_preserves_behaviour() {
    big_stack(|| {
        let (mut renamed, mut skipped) = (0, 0);
        for path in peb_files("tests/run") {
            let src = std::fs::read_to_string(&path).unwrap();
            let Some(before) = run_output(&src) else {
                continue;
            };
            let an = pebble_tools::analysis::analyze(&src);
            let mut c = Client::started(SyncKind::Incremental);
            c.open(URI, &src);
            let targets: Vec<_> = an
                .index
                .defs
                .iter()
                .filter(|d| !d.name.is_empty() && d.name != "main" && !d.span.is_empty())
                .collect();
            let step = (targets.len() / 8).max(1);
            for d in targets.iter().step_by(step) {
                let at = pos_of(&src, d.span.start as usize);
                let r = c.request(
                    "textDocument/rename",
                    json!({"textDocument": {"uri": URI}, "position": at, "newName": "renamed_zz"}),
                );
                if r.get("error").is_some() {
                    skipped += 1;
                    continue;
                }
                let edits = &r["result"]["changes"][URI];
                let new_src = apply_text_edits(&src, edits);
                let an2 = pebble_tools::analysis::analyze(&new_src);
                assert!(
                    !an2.has_errors(),
                    "{}: renaming `{}` ({:?}) broke the program:\n{}\n{}",
                    path.display(),
                    d.name,
                    d.kind,
                    edits,
                    pebble_tools::analysis::diag::render_all(
                        &an2.diagnostics,
                        &pebble_tools::analysis::source::SourceFile::new("x", new_src.clone()),
                        &Default::default()
                    )
                );
                // Stack traces print function names, so map the new name back before comparing.
                let after = run_output(&new_src).map(|o| o.replace("renamed_zz", &d.name));
                assert_eq!(
                    after.as_deref(),
                    Some(before.as_str()),
                    "{}: renaming `{}` changed behaviour",
                    path.display(),
                    d.name
                );
                renamed += 1;
            }
        }
        assert!(
            renamed > 150,
            "only {renamed} renames exercised ({skipped} skipped)"
        );
    });
}

#[test]
fn formatting_edit_applies_to_the_formatter_output() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        let src = "fn main(){let x=1;   println(to_str(x));}\n";
        c.open(URI, src);
        let edits = c.result(
            "textDocument/formatting",
            json!({"textDocument": {"uri": URI}, "options": {}}),
        );
        assert_eq!(
            apply_text_edits(src, &edits),
            pebble_tools::fmt::format(src).unwrap()
        );
        let r = c.result("textDocument/rangeFormatting", json!({"textDocument": {"uri": URI}, "options": {}, "range": {"start": {"line": 5, "character": 0}, "end": {"line": 6, "character": 0}}}));
        assert_eq!(
            r,
            json!([]),
            "range outside the changed region yields no edit"
        );
    });
}

#[test]
fn quick_fix_for_did_you_mean() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        let src = "struct P { count: int }\nfn main() { let p = P { count: 1 }; println(to_str(p.cuont)); }\n";
        c.open(URI, src);
        let at = src.find("cuont").unwrap();
        let actions = c.result("textDocument/codeAction", json!({"textDocument": {"uri": URI}, "range": {"start": pos_of(src, at), "end": pos_of(src, at)}, "context": {"diagnostics": []}}));
        let a = &actions.as_array().unwrap()[0];
        assert_eq!(a["kind"], "quickfix");
        assert_eq!(
            apply_text_edits(src, &a["edit"]["changes"][URI]),
            src.replace("cuont", "count")
        );
    });
}
