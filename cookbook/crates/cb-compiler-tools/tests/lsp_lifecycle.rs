//! Language-server lifecycle, driven in-process: initialize and shutdown with their error
//! codes, cancellation, coalescing a burst of edits into one analysis, and `serve` over plain
//! byte buffers.

mod common;
use common::client::*;
use common::*;
use pebble_tools::lsp::{Server, SyncKind, serve, transport};
use serde_json::{Value, json};
use std::time::Duration;

const URI: &str = "file:///t.peb";

#[test]
fn lifecycle_codes_and_errors() {
    big_stack(|| {
        let mut c = Client::new(SyncKind::Incremental);
        let r = c.request("textDocument/hover", json!({}));
        assert_eq!(
            r["error"]["code"], -32002,
            "requests before initialize are rejected"
        );
        let r = c.request("initialize", json!({}));
        assert!(
            r["result"]["capabilities"]["hoverProvider"]
                .as_bool()
                .unwrap()
        );
        assert_eq!(c.request("initialize", json!({}))["error"]["code"], -32600);
        assert_eq!(
            c.request("nonsense/method", json!({}))["error"]["code"],
            -32601
        );
        let out = c.server.handle_bytes(b"{ not json");
        assert_eq!(out[0]["error"]["code"], -32700);
        assert_eq!(out[0]["id"], Value::Null);
        let out = c.server.handle(json!([1, 2]));
        assert_eq!(out[0]["error"]["code"], -32600);
        assert_eq!(c.request("shutdown", Value::Null)["result"], Value::Null);
        assert_eq!(
            c.request("textDocument/hover", json!({}))["error"]["code"],
            -32600
        );
        assert_eq!(c.server.exit_code(), None);
        c.notify("exit", Value::Null);
        assert_eq!(c.server.exit_code(), Some(0));
        let mut c = Client::started(SyncKind::Full);
        c.notify("exit", Value::Null);
        assert_eq!(c.server.exit_code(), Some(1), "exit without shutdown");
    });
}

#[test]
fn cancellation_in_the_same_batch() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        c.open(URI, "fn main() {}\n");
        let hover = |id: i64| json!({"jsonrpc": "2.0", "id": id, "method": "textDocument/hover", "params": c.at(URI, 0, 4)});
        let out = c.server.process(vec![
            hover(50),
            json!({"jsonrpc": "2.0", "method": "$/cancelRequest", "params": {"id": 50}}),
            hover(51),
        ]);
        assert_eq!(out[0]["error"]["code"], -32800);
        assert!(out[1].get("result").is_some(), "other requests still run");
    });
}

#[test]
fn rapid_edits_coalesce_into_one_analysis_latest_version_wins() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        c.open(URI, "fn main() {}\n");
        let before = c.server.analyses;
        let msgs: Vec<Value> = (2..=101)
            .map(|v| {
                json!({"jsonrpc": "2.0", "method": "textDocument/didChange", "params": {
                    "textDocument": {"uri": URI, "version": v},
                    "contentChanges": [{"range": {"start": {"line": 0, "character": 11}, "end": {"line": 0, "character": 11}}, "text": " "}]}})
            })
            .collect();
        let out = c.server.process(msgs);
        assert_eq!(
            c.server.analyses - before,
            1,
            "one analysis for the whole burst"
        );
        let published: Vec<&Value> = out
            .iter()
            .filter(|m| m["method"] == "textDocument/publishDiagnostics")
            .collect();
        assert_eq!(published.len(), 1);
        assert_eq!(published[0]["params"]["version"], 101);
        assert_eq!(
            c.server.document_text(URI).unwrap().len(),
            "fn main() {}\n".len() + 100
        );
        // A stale version that overtakes is ignored.
        c.notify("textDocument/didChange", json!({"textDocument": {"uri": URI, "version": 3}, "contentChanges": [{"text": "garbage"}]}));
        assert_ne!(c.server.document_text(URI).unwrap(), "garbage");
    });
}

#[test]
fn serve_over_byte_buffers() {
    big_stack(|| {
        let msgs = [
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
            json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument": {"uri": URI, "version": 1, "text": "fn main() { let x: int = \"s\"; }"}}}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "shutdown"}),
            json!({"jsonrpc": "2.0", "method": "exit"}),
        ];
        let mut input = Vec::new();
        input.extend(transport::frame(&msgs[0]));
        input.extend(b"Content-Length: 5\r\n\r\n{bad}"); // malformed JSON frame
        for m in &msgs[1..] {
            input.extend(transport::frame(m));
        }
        let mut server = Server::new(SyncKind::Incremental);
        let mut out = Vec::new();
        let code = serve(
            &mut server,
            std::io::Cursor::new(input),
            &mut out,
            Duration::ZERO,
        );
        assert_eq!(code, 0);
        let mut r = std::io::Cursor::new(out);
        let mut got = Vec::new();
        while let Some(b) = transport::read_message(&mut r).unwrap() {
            got.push(serde_json::from_slice::<Value>(&b).unwrap());
        }
        assert!(got.iter().any(|m| m["error"]["code"] == -32700));
        assert!(got.iter().any(|m| {
            m["method"] == "textDocument/publishDiagnostics"
                && m["params"]["diagnostics"]
                    .as_array()
                    .is_some_and(|d| !d.is_empty())
        }));
        assert!(got.iter().any(|m| m["id"] == 2 && m["result"].is_null()));
        // End of input without `exit` is an unclean shutdown.
        let mut server = Server::new(SyncKind::Full);
        let code = serve(
            &mut server,
            std::io::Cursor::new(transport::frame(&msgs[0])),
            &mut Vec::new(),
            Duration::ZERO,
        );
        assert_eq!(code, 1);
    });
}
