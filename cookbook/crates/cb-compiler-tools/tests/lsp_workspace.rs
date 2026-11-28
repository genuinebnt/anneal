//! Multi-document features, driven in-process: workspace folders and watched files feed
//! workspace symbols (scanned, cached and capped), and the analysis cache is keyed by document
//! version.

mod common;
use common::client::*;
use common::fixtures::*;
use common::*;
use pebble_tools::lsp::SyncKind;
use pebble_tools::lsp::workspace::path_to_uri;
use serde_json::{Value, json};
use std::path::PathBuf;

const URI: &str = "file:///nav.peb";

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pebble_ws_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn names(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn workspace_symbols_scan_folders_cache_and_watch_files() {
    big_stack(|| {
        let dir = temp_dir("sym");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        std::fs::write(
            dir.join("a.peb"),
            "fn parse_item() {}\nfn main() {}\nstruct ParseState { depth: int }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("sub/b.peb"),
            "enum Token { Plus, Minus(int) }\nconst LIMIT: int = 3;\nfn tokenize() {}\n",
        )
        .unwrap();
        std::fs::write(dir.join("target/skip.peb"), "fn skipped_in_target() {}\n").unwrap();
        std::fs::write(dir.join(".hidden/skip.peb"), "fn skipped_hidden() {}\n").unwrap();
        std::fs::write(dir.join("notes.txt"), "fn not_pebble() {}\n").unwrap();
        let root = path_to_uri(&dir);

        let mut c = Client::new(SyncKind::Incremental);
        let init = c.request("initialize", json!({"rootUri": root, "capabilities": {"workspace": {"didChangeWatchedFiles": {"dynamicRegistration": true}}}}));
        assert_eq!(
            init["result"]["capabilities"]["workspaceSymbolProvider"],
            true
        );
        assert_eq!(
            init["result"]["capabilities"]["workspace"]["workspaceFolders"]["supported"],
            true
        );
        let out = c.notify("initialized", json!({}));
        let reg = out
            .iter()
            .find(|m| m["method"] == "client/registerCapability")
            .expect("dynamic registration of the file watcher");
        assert_eq!(
            reg["params"]["registrations"][0]["registerOptions"]["watchers"][0]["globPattern"],
            "**/*.peb"
        );
        assert_eq!(
            c.server.workspace.files().len(),
            2,
            "target/, hidden dirs and non-.peb files are skipped"
        );

        let all = names(&c.result("workspace/symbol", json!({"query": ""})));
        for want in [
            "parse_item",
            "main",
            "ParseState",
            "depth",
            "Token",
            "Plus",
            "Minus",
            "LIMIT",
            "tokenize",
        ] {
            assert!(all.contains(&want.to_string()), "{want} in {all:?}");
        }
        assert!(
            !all.iter()
                .any(|n| n.starts_with("skipped") || n == "not_pebble")
        );
        let analyses = c.server.workspace.disk_analyses;
        assert_eq!(analyses, 2);

        // fuzzy ranking: exact, prefix, then hump (initials), then subsequence
        let r = c.result("workspace/symbol", json!({"query": "parse"}));
        assert_eq!(names(&r)[..2], ["parse_item", "ParseState"], "{r}");
        let r = c.result("workspace/symbol", json!({"query": "pi"}));
        assert_eq!(names(&r)[0], "parse_item", "initials of snake_case");
        let r = c.result("workspace/symbol", json!({"query": "PS"}));
        assert_eq!(names(&r)[0], "ParseState", "initials of CamelCase");
        let r = c.result("workspace/symbol", json!({"query": "plus"}));
        assert_eq!(r[0]["name"], "Plus");
        assert_eq!(r[0]["containerName"], "Token");
        assert_eq!(r[0]["kind"], 22);
        assert!(
            r[0]["location"]["uri"]
                .as_str()
                .unwrap()
                .ends_with("/sub/b.peb")
        );
        assert_eq!(
            c.server.workspace.disk_analyses, analyses,
            "unchanged files are served from the cache"
        );

        // an open document replaces its on-disk version in results (unsaved edits are searchable)
        let a_uri = path_to_uri(&dir.join("a.peb"));
        c.open(&a_uri, "fn parse_item_renamed() {}\n");
        let r = names(&c.result("workspace/symbol", json!({"query": "parse"})));
        assert!(
            r.contains(&"parse_item_renamed".to_string())
                && !r.contains(&"parse_item".to_string())
                && !r.contains(&"ParseState".to_string()),
            "{r:?}"
        );
        c.notify(
            "textDocument/didClose",
            json!({"textDocument": {"uri": a_uri}}),
        );
        let r = names(&c.result("workspace/symbol", json!({"query": "parse"})));
        assert!(
            r.contains(&"parse_item".to_string()),
            "closing falls back to disk: {r:?}"
        );

        // didChangeWatchedFiles: created, changed, deleted
        std::fs::write(dir.join("c.peb"), "fn created_later() {}\n").unwrap();
        c.notify(
            "workspace/didChangeWatchedFiles",
            json!({"changes": [{"uri": path_to_uri(&dir.join("c.peb")), "type": 1}]}),
        );
        assert!(
            names(&c.result("workspace/symbol", json!({"query": "created"})))
                .contains(&"created_later".to_string())
        );
        std::fs::write(
            dir.join("c.peb"),
            "fn changed_name_here() {}\nfn extra() {}\n",
        )
        .unwrap();
        c.notify(
            "workspace/didChangeWatchedFiles",
            json!({"changes": [{"uri": path_to_uri(&dir.join("c.peb")), "type": 2}]}),
        );
        assert!(names(&c.result("workspace/symbol", json!({"query": "created"}))).is_empty());
        assert!(
            names(&c.result("workspace/symbol", json!({"query": "changed"})))
                .contains(&"changed_name_here".to_string())
        );
        std::fs::remove_file(dir.join("c.peb")).unwrap();
        c.notify(
            "workspace/didChangeWatchedFiles",
            json!({"changes": [{"uri": path_to_uri(&dir.join("c.peb")), "type": 3}]}),
        );
        assert!(names(&c.result("workspace/symbol", json!({"query": "changed"}))).is_empty());
        // events for files outside the workspace or not .peb are ignored
        c.notify("workspace/didChangeWatchedFiles", json!({"changes": [{"uri": "file:///elsewhere/x.peb", "type": 1}, {"uri": path_to_uri(&dir.join("n.txt")), "type": 1}]}));
        assert_eq!(c.server.workspace.files().len(), 2);

        // workspace folder changes
        let other = temp_dir("sym2");
        std::fs::write(other.join("z.peb"), "fn zeta_function() {}\n").unwrap();
        c.notify(
            "workspace/didChangeWorkspaceFolders",
            json!({"event": {"added": [{"uri": path_to_uri(&other), "name": "o"}], "removed": []}}),
        );
        assert!(
            names(&c.result("workspace/symbol", json!({"query": "zeta"})))
                .contains(&"zeta_function".to_string())
        );
        c.notify(
            "workspace/didChangeWorkspaceFolders",
            json!({"event": {"added": [], "removed": [{"uri": path_to_uri(&other), "name": "o"}]}}),
        );
        assert!(names(&c.result("workspace/symbol", json!({"query": "zeta"}))).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    });
}

#[test]
fn workspace_scan_is_capped() {
    let dir = temp_dir("cap");
    for i in 0..2100 {
        std::fs::write(dir.join(format!("f{i:04}.peb")), "fn f() {}\n").unwrap();
    }
    let mut ws = pebble_tools::lsp::workspace::Workspace::default();
    ws.set_folders(vec![dir.clone()]);
    assert_eq!(ws.files().len(), pebble_tools::lsp::workspace::MAX_FILES);
    assert!(ws.truncated);
    // depth cap: a file 20 levels down is not found
    let deep = temp_dir("deep");
    let mut p = deep.clone();
    for i in 0..20 {
        p = p.join(format!("d{i}"));
    }
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("deep.peb"), "fn f() {}\n").unwrap();
    std::fs::write(deep.join("top.peb"), "fn f() {}\n").unwrap();
    let mut ws = pebble_tools::lsp::workspace::Workspace::default();
    ws.set_folders(vec![deep.clone()]);
    assert_eq!(ws.files().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&deep);
}

#[test]
fn workspace_symbols_without_folders_search_open_documents() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        c.open("file:///one.peb", "fn alpha_one() {}\n");
        c.open(
            "file:///two.peb",
            "fn alpha_two() {}\nstruct Alpha { f: int }\n",
        );
        let r = c.result("workspace/symbol", json!({"query": "alpha"}));
        assert_eq!(
            names(&r),
            ["Alpha", "alpha_one", "alpha_two"].map(String::from),
            "case-sensitive prefix beats case-insensitive; ties by name: {r}"
        );
        let r = c.result("workspace/symbol", json!({"query": "zzz"}));
        assert_eq!(r, json!([]));
    });
}

// ---------------------------------------------------------------- analysis cache

#[test]
fn analysis_cache_is_keyed_by_version() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        c.open(URI, NAV);
        assert_eq!(
            c.server.analyses, 1,
            "didOpen analyses once for the diagnostics"
        );
        for _ in 0..5 {
            c.result("textDocument/hover", pos_params(URI, NAV, "helper", 0));
            c.result(
                "textDocument/documentSymbol",
                json!({"textDocument": td(URI)}),
            );
            c.result(
                "textDocument/semanticTokens/full",
                json!({"textDocument": td(URI)}),
            );
        }
        assert_eq!(
            c.server.analyses, 1,
            "requests at one version share one analysis"
        );
        let change = |v: i64, text: &str| json!({"textDocument": {"uri": URI, "version": v}, "contentChanges": [{"text": text}]});
        c.notify("textDocument/didChange", change(2, "fn main() {}\n"));
        assert_eq!(c.server.analyses, 2);
        c.result(
            "textDocument/hover",
            pos_params(URI, "fn main() {}\n", "main", 0),
        );
        assert_eq!(c.server.analyses, 2);
        // A client that reuses a version number for different text must still get fresh results.
        c.notify("textDocument/didChange", change(2, "fn other() {}\n"));
        let syms = c.result(
            "textDocument/documentSymbol",
            json!({"textDocument": td(URI)}),
        );
        assert_eq!(syms[0]["name"], "other");
        assert_eq!(c.server.analyses, 3);
        assert_eq!(c.server.document_version(URI), Some(2));
    });
}
