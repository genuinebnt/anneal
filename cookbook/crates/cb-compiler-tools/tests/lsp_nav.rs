//! Navigation, driven in-process: documentHighlight (reads and writes), references with and
//! without the declaration, selectionRange over the whole corpus, call hierarchy and
//! typeDefinition.

mod common;
use common::client::*;
use common::fixtures::*;
use common::*;
use pebble_tools::lsp::SyncKind;
use serde_json::{Value, json};

const URI: &str = "file:///nav.peb";

#[test]
fn document_highlight_marks_reads_and_writes() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        c.open(URI, NAV);
        let kinds = |r: &Value| {
            r.as_array()
                .unwrap()
                .iter()
                .map(|h| h["kind"].as_u64().unwrap())
                .collect::<Vec<_>>()
        };
        // `p`: declaration (write), `p.x = ..` (write through the place), `p.y`, `p.x` (reads)
        let r = c.result(
            "textDocument/documentHighlight",
            pos_params(URI, NAV, "p.y", 0),
        );
        assert_eq!(kinds(&r), [3, 3, 2, 2], "{r}");
        // the field `x`: declaration, struct-literal name, assignment target `p.x =`, read `p.x`
        let r = c.result(
            "textDocument/documentHighlight",
            pos_params(URI, NAV, "x: int", 0),
        );
        assert_eq!(r.as_array().unwrap().len(), 4, "{r}");
        assert_eq!(kinds(&r)[0], 3);
        assert_eq!(
            kinds(&r).iter().filter(|k| **k == 3).count(),
            2,
            "declaration and the assignment target: {r}"
        );
        // `helper`: declaration + 3 uses
        let r = c.result(
            "textDocument/documentHighlight",
            pos_params(URI, NAV, "helper(n", 0),
        );
        assert_eq!(kinds(&r), [3, 2, 2, 2]);
        // nothing under the cursor: null
        let r = c.result(
            "textDocument/documentHighlight",
            pos_params(URI, NAV, "-> int {", 0),
        );
        assert!(r.is_null());
    });
}

#[test]
fn references_respect_include_declaration() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        c.open(URI, NAV);
        let ask = |c: &mut Client, include: bool, needle: &str, nth: usize| {
            let mut p = pos_params(URI, NAV, needle, nth);
            p["context"] = json!({"includeDeclaration": include});
            c.result("textDocument/references", p)
        };
        let with = ask(&mut c, true, "helper(p.y", 0);
        let without = ask(&mut c, false, "helper(p.y", 0);
        assert_eq!(with.as_array().unwrap().len(), 4);
        assert_eq!(without.as_array().unwrap().len(), 3);
        assert!(
            with.as_array().unwrap().iter().any(|l| line_of(l) == 8),
            "declaration is on line 9: {with}"
        );
        assert!(!without.as_array().unwrap().iter().any(|l| line_of(l) == 8));
        // from the declaration site the answer is the same set
        assert_eq!(ask(&mut c, true, "helper(n: int", 0), with);
        // variants and fields
        assert_eq!(
            ask(&mut c, true, "Circle", 1).as_array().unwrap().len(),
            3,
            "variant: declaration, pattern, construction"
        );
        assert_eq!(ask(&mut c, false, "Circle", 1).as_array().unwrap().len(), 2);
        assert_eq!(ask(&mut c, true, "y: int", 0).as_array().unwrap().len(), 3);
        // default (no context) includes the declaration
        let r = c.result(
            "textDocument/references",
            pos_params(URI, NAV, "helper(p.y", 0),
        );
        assert_eq!(r.as_array().unwrap().len(), 4);
    });
}

fn contains(outer: &Value, inner: &Value) -> bool {
    let key = |p: &Value| {
        (
            p["line"].as_u64().unwrap(),
            p["character"].as_u64().unwrap(),
        )
    };
    key(&outer["start"]) <= key(&inner["start"]) && key(&inner["end"]) <= key(&outer["end"])
}

#[test]
fn selection_ranges_nest_strictly_outward_over_the_corpus() {
    big_stack(|| {
        let mut rng = Rng::new(3);
        let mut chains = 0;
        for (path, text) in corpus().into_iter().take(40) {
            let mut c = Client::started(SyncKind::Incremental);
            c.open(URI, &text);
            let positions: Vec<Value> = (0..25)
                .map(|_| {
                    let mut off = rng.below(text.len() + 1);
                    while !text.is_char_boundary(off) {
                        off -= 1;
                    }
                    let (l, ch) = lsp_position(&text, off);
                    json!({"line": l, "character": ch})
                })
                .collect();
            let r = c.result(
                "textDocument/selectionRange",
                json!({"textDocument": td(URI), "positions": positions}),
            );
            let r = r.as_array().unwrap();
            assert_eq!(r.len(), positions.len());
            for (pos, sel) in positions.iter().zip(r) {
                let mut cur = sel;
                assert!(
                    contains(&cur["range"], &json!({"start": pos, "end": pos})),
                    "{}: innermost range must contain the cursor",
                    path.display()
                );
                let mut last_range = cur["range"].clone();
                let mut depth = 1;
                while let Some(parent) = cur.get("parent") {
                    assert!(
                        contains(&parent["range"], &last_range),
                        "{}: parent contains child",
                        path.display()
                    );
                    assert_ne!(
                        parent["range"],
                        last_range,
                        "{}: strictly growing",
                        path.display()
                    );
                    last_range = parent["range"].clone();
                    cur = parent;
                    depth += 1;
                }
                let whole = lsp_position(&text, text.len());
                assert_eq!(
                    last_range["start"],
                    json!({"line": 0, "character": 0}),
                    "outermost starts at 0"
                );
                assert_eq!(
                    (
                        last_range["end"]["line"].as_u64().unwrap() as usize,
                        last_range["end"]["character"].as_u64().unwrap() as usize
                    ),
                    whole,
                    "outermost covers the file"
                );
                chains += 1;
                assert!(depth >= 1);
            }
        }
        assert!(chains > 500);
        // a concrete chain: identifier, call, statement, block, function, file
        let mut c = Client::started(SyncKind::Incremental);
        c.open(URI, NAV);
        let r = c.result(
            "textDocument/selectionRange",
            json!({"textDocument": td(URI), "positions": [at(NAV, "helper(p.y", 0)]}),
        );
        let mut depth = 0;
        let mut cur = &r[0];
        let first = cur["range"].clone();
        assert_eq!(
            first["end"]["character"].as_u64().unwrap()
                - first["start"]["character"].as_u64().unwrap(),
            6,
            "starts at the identifier `helper`: {first}"
        );
        while let Some(p) = cur.get("parent") {
            cur = p;
            depth += 1;
        }
        assert!(depth >= 5, "depth {depth}");
    });
}

#[test]
fn call_hierarchy_incoming_and_outgoing() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        c.open(URI, NAV);
        let prep = c.result(
            "textDocument/prepareCallHierarchy",
            pos_params(URI, NAV, "helper(n: int", 0),
        );
        assert_eq!(prep.as_array().unwrap().len(), 1);
        assert_eq!(prep[0]["name"], "helper");
        assert_eq!(prep[0]["kind"], 12);
        assert!(
            c.result(
                "textDocument/prepareCallHierarchy",
                pos_params(URI, NAV, "Point {", 0)
            )
            .is_null(),
            "a struct is not callable"
        );
        let incoming = c.result("callHierarchy/incomingCalls", json!({"item": prep[0]}));
        let inc: Vec<(String, usize)> = incoming
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                (
                    i["from"]["name"].as_str().unwrap().to_string(),
                    i["fromRanges"].as_array().unwrap().len(),
                )
            })
            .collect();
        assert_eq!(
            inc,
            [("twice".to_string(), 2), ("main".to_string(), 1)],
            "{incoming}"
        );
        // outgoing from main: area, helper, twice (sorted by definition order), built-ins excluded
        let main = c.result(
            "textDocument/prepareCallHierarchy",
            pos_params(URI, NAV, "main()", 0),
        );
        let outgoing = c.result("callHierarchy/outgoingCalls", json!({"item": main[0]}));
        let out: Vec<(String, usize)> = outgoing
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                (
                    i["to"]["name"].as_str().unwrap().to_string(),
                    i["fromRanges"].as_array().unwrap().len(),
                )
            })
            .collect();
        assert_eq!(
            out,
            [
                ("area".to_string(), 1),
                ("helper".to_string(), 1),
                ("twice".to_string(), 1)
            ],
            "{outgoing}"
        );
        let twice = c.result(
            "textDocument/prepareCallHierarchy",
            pos_params(URI, NAV, "twice(n", 0),
        );
        let outgoing = c.result("callHierarchy/outgoingCalls", json!({"item": twice[0]}));
        assert_eq!(outgoing[0]["fromRanges"].as_array().unwrap().len(), 2);
        // main is called by nobody
        assert_eq!(
            c.result("callHierarchy/incomingCalls", json!({"item": main[0]})),
            json!([])
        );
        // the item resolves from a use site too
        let from_use = c.result(
            "textDocument/prepareCallHierarchy",
            pos_params(URI, NAV, "helper(p.y", 0),
        );
        assert_eq!(from_use[0]["selectionRange"], prep[0]["selectionRange"]);
        // recursion: a function that calls itself is its own caller
        let rec = "fn fact(n: int) -> int { if n < 2 { 1 } else { n * fact(n - 1) } }\nfn main() { println(to_str(fact(5))); }\n";
        c.open("file:///rec.peb", rec);
        let item = c.result(
            "textDocument/prepareCallHierarchy",
            pos_params("file:///rec.peb", rec, "fact(n", 0),
        );
        let incoming = c.result("callHierarchy/incomingCalls", json!({"item": item[0]}));
        let from: Vec<&str> = incoming
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["from"]["name"].as_str().unwrap())
            .collect();
        assert_eq!(from, ["fact", "main"]);
    });
}

#[test]
fn type_definition_jumps_to_the_struct_or_enum() {
    big_stack(|| {
        let mut c = Client::started(SyncKind::Incremental);
        c.open(URI, NAV);
        let ask = |c: &mut Client, needle: &str, nth: usize| {
            c.result(
                "textDocument/typeDefinition",
                pos_params(URI, NAV, needle, nth),
            )
        };
        let p = ask(&mut c, "p.y", 0);
        assert_eq!(
            line_of(&p),
            0,
            "variable of type Point -> struct Point: {p}"
        );
        let s = ask(&mut c, "s {", 0);
        assert_eq!(line_of(&s), 1, "parameter of type Shape -> enum Shape");
        assert_eq!(
            line_of(&ask(&mut c, "Circle(2)", 0)),
            1,
            "variant -> its enum"
        );
        assert!(
            ask(&mut c, "total", 0).is_null(),
            "int has no definition in the file"
        );
        assert!(ask(&mut c, "n + 1", 0).is_null());
        // a function returning a struct jumps to that struct
        let src = "struct Box2 { v: int }\nfn make() -> Box2 { Box2 { v: 1 } }\nfn main() { let b = make(); println(to_str(b.v)); }\n";
        c.open("file:///t2.peb", src);
        let r = c.result(
            "textDocument/typeDefinition",
            pos_params("file:///t2.peb", src, "b.v", 0),
        );
        assert_eq!(line_of(&r), 0);
        let r = c.result(
            "textDocument/typeDefinition",
            pos_params("file:///t2.peb", src, "make()", 1),
        );
        assert_eq!(line_of(&r), 0, "callee of a fn returning Box2");
    });
}
