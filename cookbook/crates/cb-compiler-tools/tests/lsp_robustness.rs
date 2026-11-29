//! Robustness, driven in-process: random JSON-RPC messages and random edits never make the
//! server panic, and a 5000-line file is answered within a time budget.

mod common;
use common::client::*;
use common::fixtures::*;
use common::*;
use pebble_tools::lsp::SyncKind;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const URI: &str = "file:///t.peb";

fn random_json(rng: &mut Rng, depth: usize) -> Value {
    match rng.below(if depth > 3 { 6 } else { 9 }) {
        0 => Value::Null,
        1 => json!(rng.below(200) as i64 - 20),
        2 => json!(rng.next()),
        3 => json!(["", "x", "😀é", "file:///t.peb", "fn", "\u{0}", "::"][rng.below(7)]),
        4 => json!(rng.chance(50)),
        5 => json!(-1.5e300),
        6 => Value::Array(
            (0..rng.below(3))
                .map(|_| random_json(rng, depth + 1))
                .collect(),
        ),
        7 => json!({"line": rng.below(30), "character": rng.below(80)}),
        _ => {
            let keys = [
                "textDocument",
                "uri",
                "position",
                "range",
                "start",
                "end",
                "line",
                "character",
                "text",
                "version",
                "contentChanges",
                "newName",
                "context",
                "query",
                "id",
                "label",
                "data",
            ];
            Value::Object(
                (0..rng.below(5))
                    .map(|_| {
                        (
                            keys[rng.below(keys.len())].to_string(),
                            random_json(rng, depth + 1),
                        )
                    })
                    .collect(),
            )
        }
    }
}

#[test]
fn fuzz_random_messages_and_edits_never_panic() {
    big_stack(|| {
        let methods = [
            "initialize",
            "shutdown",
            "textDocument/didOpen",
            "textDocument/didChange",
            "textDocument/didClose",
            "textDocument/hover",
            "textDocument/definition",
            "textDocument/references",
            "textDocument/rename",
            "textDocument/prepareRename",
            "textDocument/documentSymbol",
            "textDocument/completion",
            "completionItem/resolve",
            "textDocument/signatureHelp",
            "textDocument/semanticTokens/full",
            "textDocument/formatting",
            "textDocument/rangeFormatting",
            "textDocument/codeAction",
            "textDocument/inlayHint",
            "textDocument/foldingRange",
            "workspace/didChangeConfiguration",
            "$/cancelRequest",
            "bogus",
        ];
        let corpus = corpus();
        let mut rng = Rng::new(2024);
        let mut c = Client::started(SyncKind::Incremental);
        let mut text = corpus[0].1.clone();
        c.open(URI, &text);
        for i in 0..5000 {
            let method = *rng.pick(&methods);
            if method == "shutdown" || method == "initialize" {
                continue; // keep the session alive; lifecycle has its own tests
            }
            let msg = match rng.below(4) {
                // well-formed params with random garbage values
                0 => {
                    json!({"jsonrpc": "2.0", "id": i, "method": method, "params": random_json(&mut rng, 0)})
                }
                // plausible params at random positions (often past the end)
                1 => {
                    json!({"jsonrpc": "2.0", "id": i, "method": method, "params": {"textDocument": {"uri": URI}, "position": {"line": rng.below(60), "character": rng.below(120)},
                    "range": {"start": {"line": rng.below(40), "character": rng.below(80)}, "end": {"line": rng.below(60), "character": rng.below(80)}}, "newName": *rng.pick(&["zz", "", "fn", "a b", "😀"]), "options": {}, "context": {"diagnostics": []}}})
                }
                // random edits applied to the document
                2 => {
                    let (sl, sc, el, ec, new) = random_edit(&mut rng, &text);
                    text = apply_edit_utf16(&text, sl, sc, el, ec, &new);
                    json!({"jsonrpc": "2.0", "method": "textDocument/didChange", "params": {"textDocument": {"uri": URI, "version": i + 10}, "contentChanges": [{"range": {"start": {"line": sl, "character": sc}, "end": {"line": el, "character": ec}}, "text": new}]}})
                }
                // arbitrary shapes
                _ => random_json(&mut rng, 0),
            };
            let out = c.server.handle(msg.clone());
            if let Some(id) = msg.get("id").filter(|_| msg.get("method").is_some()) {
                let resp = out.iter().find(|m| m.get("id") == Some(id));
                assert!(
                    resp.is_some_and(|r| r.get("result").is_some() != r.get("error").is_some()),
                    "bad response for {msg}: {out:?}"
                );
            }
            assert_eq!(c.server.internal_errors, 0, "handler panicked on {msg}");
            if c.server.exit_code().is_some() {
                break;
            }
        }
    });
}

#[test]
fn five_thousand_line_file_answers_within_budget() {
    big_stack(|| {
        let mut src = String::from("struct Acc { total: int, count: int }\n\n");
        for i in 0..230 {
            src.push_str(&format!(
                "/// Adds up to `n` using accumulator {i}.\nfn work_{i}(n: int) -> int {{\n    let mut acc = Acc {{ total: 0, count: 0 }};\n    let mut i = 0;\n    while i < n {{\n        if i % 2 == 0 {{\n            acc.total += i * {i};\n        }} else {{\n            acc.total -= 1;\n        }}\n        acc.count += 1;\n        i += 1;\n    }}\n    let label = \"run {i} 😀\";\n    match acc.count {{\n        0 => 0,\n        1 => acc.total,\n        _ => acc.total + len(label),\n    }}\n}}\n\n"
            ));
        }
        src.push_str("fn main() {\n    let mut s = 0;\n");
        for i in 0..230 {
            src.push_str(&format!("    s += work_{i}(3);\n"));
        }
        src.push_str("    println(to_str(s));\n}\n");
        let lines = src.lines().count();
        assert!(lines >= 5000, "{lines} lines");
        let mut c = Client::started(SyncKind::Incremental);
        let t = Instant::now();
        let d = c.open(URI, &src);
        let open_time = t.elapsed();
        assert!(
            d.as_array()
                .is_some_and(|d| d.iter().all(|x| x["severity"] != 1)),
            "{d}"
        );
        println!("5000-line file ({lines} lines): didOpen + analysis + diagnostics {open_time:?}");
        let mid = c.at(URI, lines / 2 + 3, 10);
        let mut budget = vec![
            ("hover", "textDocument/hover", mid.clone()),
            ("definition", "textDocument/definition", mid.clone()),
            ("completion", "textDocument/completion", mid.clone()),
            ("references", "textDocument/references", {
                let mut p = c.at(URI, 3, 4);
                p["context"] = json!({"includeDeclaration": true});
                p
            }),
            (
                "documentSymbol",
                "textDocument/documentSymbol",
                c.at(URI, 0, 0),
            ),
            (
                "semanticTokens",
                "textDocument/semanticTokens/full",
                c.at(URI, 0, 0),
            ),
            ("foldingRange", "textDocument/foldingRange", c.at(URI, 0, 0)),
            ("inlayHint", "textDocument/inlayHint", c.at(URI, 0, 0)),
            (
                "formatting",
                "textDocument/formatting",
                json!({"textDocument": {"uri": URI}, "options": {}}),
            ),
        ];
        for (name, method, params) in budget.drain(..) {
            let t = Instant::now();
            let r = c.request(method, params);
            let dt = t.elapsed();
            println!("  {name:<15} {dt:?}");
            assert!(r.get("error").is_none(), "{name}: {r}");
            assert!(dt < Duration::from_secs(3), "{name} took {dt:?}");
        }
        assert!(
            open_time < Duration::from_secs(10),
            "analysis took {open_time:?}"
        );
        // An edit re-analyses once and diagnostics stay fast.
        let t = Instant::now();
        c.notify("textDocument/didChange", json!({"textDocument": {"uri": URI, "version": 2}, "contentChanges": [{"range": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 0}}, "text": "    // edit\n"}]}));
        println!("  incremental edit + diagnostics {:?}", t.elapsed());
    });
}
