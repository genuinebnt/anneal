//! Semantic tokens, driven in-process: a range request is the filtered full result, a delta
//! applied to the previous result equals a full recompute over 500 random edits, and the
//! result cache stays bounded.

mod common;
use common::client::*;
use common::fixtures::*;
use common::*;
use pebble_tools::lsp::SyncKind;
use serde_json::{Value, json};

const URI: &str = "file:///nav.peb";

fn decode(data: &Value) -> Vec<(u64, u64, u64, u64, u64)> {
    let d: Vec<u64> = data
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    assert_eq!(d.len() % 5, 0);
    let (mut line, mut col) = (0, 0);
    d.chunks(5)
        .map(|t| {
            line += t[0];
            col = if t[0] == 0 { col + t[1] } else { t[1] };
            (line, col, t[2], t[3], t[4])
        })
        .collect()
}

#[test]
fn semantic_token_range_is_the_filtered_full_result() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        let src = std::fs::read_to_string(compiler_dir().join("tests/run/expr_eval.peb")).unwrap();
        c.open(URI, &src);
        let full = decode(
            &c.result(
                "textDocument/semanticTokens/full",
                json!({"textDocument": td(URI)}),
            )["data"],
        );
        assert!(full.len() > 50);
        let lines = src.lines().count() as u64;
        let mut rng = Rng::new(11);
        for _ in 0..60 {
            let (a, b) = (
                rng.below(lines as usize + 2) as u64,
                rng.below(lines as usize + 2) as u64,
            );
            let (ca, cb) = (rng.below(12) as u64, rng.below(12) as u64);
            let (s, e) = if (a, ca) <= (b, cb) {
                ((a, ca), (b, cb))
            } else {
                ((b, cb), (a, ca))
            };
            let r = c.result("textDocument/semanticTokens/range", json!({"textDocument": td(URI), "range": {"start": {"line": s.0, "character": s.1}, "end": {"line": e.0, "character": e.1}}}));
            let got = decode(&r["data"]);
            let want: Vec<_> = full
                .iter()
                .copied()
                .filter(|&(l, ch, n, _, _)| (l, ch) < e && (l, ch + n) > s)
                .collect();
            assert_eq!(got, want, "range {s:?}..{e:?}");
        }
        // the whole document as a range equals the full result
        let r = c.result("textDocument/semanticTokens/range", json!({"textDocument": td(URI), "range": {"start": {"line": 0, "character": 0}, "end": {"line": lines + 5, "character": 0}}}));
        assert_eq!(decode(&r["data"]), full);
    });
}

fn apply_delta(old: &[u64], edits: &Value) -> Vec<u64> {
    let mut out = old.to_vec();
    let mut es: Vec<(usize, usize, Vec<u64>)> = edits
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["start"].as_u64().unwrap() as usize,
                e["deleteCount"].as_u64().unwrap() as usize,
                e["data"]
                    .as_array()
                    .map(|d| d.iter().map(|v| v.as_u64().unwrap()).collect())
                    .unwrap_or_default(),
            )
        })
        .collect();
    es.sort_by_key(|e| std::cmp::Reverse(e.0));
    for (start, del, data) in es {
        out.splice(start..start + del, data);
    }
    out
}

fn ints(v: &Value) -> Vec<u64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap())
        .collect()
}

#[test]
fn semantic_token_delta_applied_equals_full_recompute_over_500_random_edits() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        let mut text =
            std::fs::read_to_string(compiler_dir().join("tests/run/expr_eval.peb")).unwrap();
        c.open(URI, &text);
        let first = c.result(
            "textDocument/semanticTokens/full",
            json!({"textDocument": td(URI)}),
        );
        let (mut prev_id, mut prev) = (
            first["resultId"].as_str().unwrap().to_string(),
            ints(&first["data"]),
        );
        let mut rng = Rng::new(21);
        let snippets = [
            "x",
            " ",
            "\n",
            "fn ",
            "let a = 1;",
            "😀",
            "// c\n",
            "}",
            "{",
            "\"s\"",
            "",
            "",
            "struct S {}",
            "(",
            ")",
        ];
        let (mut deltas, mut fulls) = (0, 0);
        for step in 0..500 {
            // random edit of 0..8 chars
            let mut a = rng.below(text.len() + 1);
            while !text.is_char_boundary(a) {
                a -= 1;
            }
            let mut b = (a + rng.below(8)).min(text.len());
            while !text.is_char_boundary(b) {
                b -= 1;
            }
            let new = rng.pick(&snippets);
            let (sl, sc) = lsp_position(&text, a);
            let (el, ec) = lsp_position(&text, b);
            c.notify(
                "textDocument/didChange",
                json!({"textDocument": {"uri": URI, "version": step + 2}, "contentChanges": [{"range": {"start": {"line": sl, "character": sc}, "end": {"line": el, "character": ec}}, "text": new}]}),
            );
            text.replace_range(a..b, new);
            if text.len() > 20_000 {
                text.truncate(10_000);
                while !text.is_char_boundary(text.len()) {
                    text.pop();
                }
                c.notify("textDocument/didChange", json!({"textDocument": {"uri": URI, "version": step + 2}, "contentChanges": [{"text": text.clone()}]}));
            }
            let r = c.result(
                "textDocument/semanticTokens/full/delta",
                json!({"textDocument": td(URI), "previousResultId": prev_id}),
            );
            let fresh = c.result(
                "textDocument/semanticTokens/full",
                json!({"textDocument": td(URI)}),
            );
            let fresh_data = ints(&fresh["data"]);
            let got = if r.get("edits").is_some() {
                deltas += 1;
                assert!(r["edits"].as_array().unwrap().len() <= 1);
                apply_delta(&prev, &r["edits"])
            } else {
                fulls += 1;
                ints(&r["data"])
            };
            assert_eq!(
                got, fresh_data,
                "step {step}: delta applied to the previous tokens must equal a full recompute"
            );
            // continue from the delta's result id (as a real client does)
            prev_id = r["resultId"].as_str().unwrap().to_string();
            prev = got;
        }
        assert!(deltas >= 450, "{deltas} deltas, {fulls} fulls");
        // unchanged text: an empty edit list
        let a = c.result(
            "textDocument/semanticTokens/full",
            json!({"textDocument": td(URI)}),
        );
        let r = c.result(
            "textDocument/semanticTokens/full/delta",
            json!({"textDocument": td(URI), "previousResultId": a["resultId"]}),
        );
        assert_eq!(r["edits"], json!([]));
    });
}

#[test]
fn semantic_token_result_cache_is_bounded() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        c.open(URI, NAV);
        let first = c.result(
            "textDocument/semanticTokens/full",
            json!({"textDocument": td(URI)}),
        );
        let old_id = first["resultId"].clone();
        for _ in 0..12 {
            c.result(
                "textDocument/semanticTokens/full",
                json!({"textDocument": td(URI)}),
            );
        }
        // the first result id was evicted: the server answers with full data, not a delta
        let r = c.result(
            "textDocument/semanticTokens/full/delta",
            json!({"textDocument": td(URI), "previousResultId": old_id}),
        );
        assert!(
            r.get("data").is_some() && r.get("edits").is_none(),
            "evicted id falls back to full tokens"
        );
        // an unknown id behaves the same
        let r = c.result(
            "textDocument/semanticTokens/full/delta",
            json!({"textDocument": td(URI), "previousResultId": "nonsense"}),
        );
        assert!(r.get("data").is_some());
        // closing the document drops its cache
        let last = c.result(
            "textDocument/semanticTokens/full",
            json!({"textDocument": td(URI)}),
        );
        c.notify("textDocument/didClose", json!({"textDocument": td(URI)}));
        c.open(URI, NAV);
        let r = c.result(
            "textDocument/semanticTokens/full/delta",
            json!({"textDocument": td(URI), "previousResultId": last["resultId"]}),
        );
        assert!(r.get("data").is_some());
    });
}
