//! Document sync, driven in-process: incremental and full sync must agree over 500 random
//! edits, diagnostics use UTF-16 columns, and broken documents still get answers.

mod common;
use common::client::*;
use common::fixtures::*;
use common::*;
use pebble_tools::lsp::SyncKind;
use serde_json::json;

const URI: &str = "file:///t.peb";

#[test]
fn incremental_and_full_sync_agree_over_500_random_edits() {
    big_stack(|| {
        let start = std::fs::read_to_string(compiler_dir().join("examples/showcase.peb")).unwrap();
        let mut inc = Client::started(SyncKind::Incremental);
        let mut full = Client::started(SyncKind::Full);
        inc.open(URI, &start);
        full.open(URI, &start);
        let mut model = start;
        let mut rng = Rng::new(99);
        for v in 2..502 {
            let (sl, sc, el, ec, new) = random_edit(&mut rng, &model);
            model = apply_edit_utf16(&model, sl, sc, el, ec, &new);
            let range = json!({"start": {"line": sl, "character": sc}, "end": {"line": el, "character": ec}});
            inc.notify("textDocument/didChange", json!({"textDocument": {"uri": URI, "version": v}, "contentChanges": [{"range": range, "text": new}]}));
            full.notify("textDocument/didChange", json!({"textDocument": {"uri": URI, "version": v}, "contentChanges": [{"text": model}]}));
            assert_eq!(
                inc.server.document_text(URI).unwrap(),
                model,
                "incremental text diverged at edit {v}"
            );
            assert_eq!(full.server.document_text(URI).unwrap(), model);
            assert_eq!(
                inc.last_diagnostics[URI], full.last_diagnostics[URI],
                "diagnostics differ at edit {v}"
            );
        }
        assert_eq!(inc.server.document_version(URI), Some(501));
    });
}

#[test]
fn diagnostics_use_utf16_columns_and_related_information() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        let src = "fn main() {\n    let s = \"😀\"; let n: int = \"oops\";\n    println(s);\n}\n";
        let d = c.open(URI, src);
        let err = d
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["severity"] == 1)
            .expect("an error");
        // 4 spaces + `let s = ` + `"😀"` (4 UTF-16 units) + `; ` + `let n: int = ` -> column 31; in bytes it would be 33.
        assert_eq!(err["range"]["start"]["character"], 31, "{err}");
        assert_eq!(err["code"], "E0301");
        assert!(
            err["relatedInformation"]
                .as_array()
                .is_some_and(|r| !r.is_empty()),
            "secondary labels become related information"
        );
        let unused = d
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == "W0501")
            .unwrap();
        assert_eq!(unused["tags"], json!([1]));
    });
}

#[test]
fn handles_broken_documents() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        let src = "struct P { x: int }\nfn main() {\n    let p = P { x: 1 };\n    p.\n    let y = (1 +;\n}\nfn broken( {\n";
        let d = c.open(URI, src);
        assert!(!d.as_array().unwrap().is_empty());
        let r = c.result("textDocument/completion", c.at(URI, 3, 6));
        let labels: Vec<&str> = r["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["label"].as_str().unwrap())
            .collect();
        assert!(
            labels.contains(&"x"),
            "field completion after `p.` despite syntax errors: {labels:?}"
        );
        for m in [
            "textDocument/hover",
            "textDocument/definition",
            "textDocument/documentSymbol",
            "textDocument/foldingRange",
            "textDocument/semanticTokens/full",
            "textDocument/inlayHint",
        ] {
            let mut p = c.at(URI, 2, 8);
            p["range"] =
                json!({"start": {"line": 0, "character": 0}, "end": {"line": 9, "character": 0}});
            assert!(c.request(m, p).get("error").is_none(), "{m}");
        }
        // Formatting a file that does not parse is best effort now (see tests/fmt_range.rs): an array, never an error.
        assert!(
            c.result(
                "textDocument/formatting",
                json!({"textDocument": {"uri": URI}, "options": {}})
            )
            .is_array()
        );
    });
}
