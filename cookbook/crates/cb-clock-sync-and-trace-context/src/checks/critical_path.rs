//! The critical-path checks: a hand-built trace with a known answer, then 600 simulated requests whose spans
//! are grouped, rebuilt into trees, checked for propagation, and blamed per service.

use std::collections::{BTreeMap, HashSet};

use crate::Rng;
use crate::critical_path::{build_tree, check_tiling, path_of, print_tree};
use crate::services::{Span, World};
use crate::trace_context::TraceParent;

fn mk(id: u64, parent: Option<u64>, svc: &'static str, start: u64, end: u64) -> Span {
    Span {
        trace_id: 1,
        span_id: id,
        parent,
        svc,
        start,
        end,
        flags: 1,
        tracestate_in: vec![],
    }
}

pub fn demo_critical_path_hand_built() {
    // R[0,100]; A[10,40] (with A1[15,30]) and B[20,90] run in parallel; C[92,98] follows.
    let spans = vec![
        mk(1, None, "frontend", 0, 100),
        mk(2, Some(1), "orders", 10, 40),
        mk(3, Some(2), "inventory", 15, 30),
        mk(4, Some(1), "payments", 20, 90),
        mk(5, Some(1), "audit", 92, 98),
    ];
    let tree = build_tree(spans);
    let segs = path_of(&tree);
    let named: Vec<(&str, u64, u64)> = segs
        .iter()
        .map(|&(i, a, b)| (tree.spans[i].svc, a, b))
        .collect();
    println!("hand-built critical path: {named:?}");
    assert_eq!(
        named,
        vec![
            ("frontend", 0, 20),
            ("payments", 20, 90),
            ("frontend", 90, 92),
            ("audit", 92, 98),
            ("frontend", 98, 100)
        ]
    );
    check_tiling(&tree, &segs);
    // orders (A) and inventory ran concurrently with payments and are NOT on the critical path.
    assert!(!named.iter().any(|s| s.0 == "orders" || s.0 == "inventory"));
}

pub fn demo_simulation() {
    let mut w = World {
        rng: Rng::new(2024),
        spans: Vec::new(),
        restarts: 0,
    };
    let (traces, mut external, mut garbage, mut unsampled) = (600u32, 0u32, 0u32, 0u32);
    let mut external_ids = Vec::new();
    for _ in 0..traces {
        let mut r = Rng::new(w.rng.next());
        let arrive = r.range(0, 1000);
        match r.range(0, 3) {
            0 => {
                // Upstream caller already traces and sampled: we must continue ITS trace under ITS parent id.
                let tp = TraceParent {
                    version: 0,
                    trace_id: r.nonzero_u128(),
                    parent_id: r.nonzero_u64(),
                    flags: 1,
                };
                external_ids.push((tp.trace_id, tp.parent_id));
                w.handle(
                    "frontend",
                    Some(&tp.to_string()),
                    Some("upstream=abc"),
                    arrive,
                );
                external += 1;
            }
            1 => {
                // Garbage header: we must start a fresh trace and not crash.
                w.handle("frontend", Some("00-NOT-A-TRACE-01"), None, arrive);
                garbage += 1;
            }
            _ => {
                w.handle("frontend", None, None, arrive);
            }
        }
    }
    assert_eq!(w.restarts, garbage);

    // Group collected spans by trace id (they arrived interleaved in completion order).
    let mut by_trace: BTreeMap<u128, Vec<Span>> = BTreeMap::new();
    let mut all_ids = HashSet::new();
    for s in &w.spans {
        assert!(all_ids.insert(s.span_id), "span ids globally unique");
        assert!(
            s.span_id != 0 && s.flags & 1 == 1,
            "only sampled spans reach the collector"
        );
        by_trace.entry(s.trace_id).or_default().push(s.clone());
    }
    let sampled_traces = by_trace.len();
    unsampled += traces - sampled_traces as u32;
    println!(
        "\nsimulation: {traces} requests ({external} with upstream context, {garbage} with a garbage header) -> {sampled_traces} sampled traces, {unsampled} dropped by the sampled flag, {} spans, all ids unique",
        w.spans.len()
    );

    // The upstream-supplied trace ids survive and their root's parent is the external span id.
    for (tid, pid) in &external_ids {
        let spans = &by_trace[tid];
        let root: Vec<&Span> = spans.iter().filter(|s| s.parent == Some(*pid)).collect();
        assert_eq!(root.len(), 1);
        assert_eq!(root[0].svc, "frontend");
    }

    let mut blame: BTreeMap<&str, u64> = BTreeMap::new();
    let mut total_ms = 0u64;
    let mut shown = false;
    for (_, spans) in by_trace {
        // The frontend span is the trace root; it appears last in completion order, never first.
        assert_eq!(spans.last().unwrap().svc, "frontend", "root completes last");
        let n = spans.len();
        let tree = build_tree(spans);
        assert_eq!(tree.spans[tree.root].svc, "frontend");
        assert!(
            (5..=9).contains(&n),
            "frontend + auth + orders + 1-2 inventory + payments + fraud = {n}"
        );
        // tracestate propagation: a callee sees its ancestors, newest first.
        for (i, s) in tree.spans.iter().enumerate() {
            let mut chain = Vec::new();
            let mut cur = Some(i);
            while let Some(c) = cur {
                chain.push(tree.spans[c].svc);
                cur = tree.spans[c]
                    .parent
                    .and_then(|p| tree.spans.iter().position(|x| x.span_id == p));
            }
            let expect: Vec<&str> = chain[1..].to_vec();
            let have: Vec<&str> = s
                .tracestate_in
                .iter()
                .map(String::as_str)
                .filter(|k| *k != "upstream")
                .collect();
            assert_eq!(have, expect, "tracestate lists ancestors newest first");
        }
        let segs = path_of(&tree);
        check_tiling(&tree, &segs);
        for &(i, a, b) in &segs {
            *blame.entry(tree.spans[i].svc).or_insert(0) += b - a;
        }
        total_ms += tree.spans[tree.root].end - tree.spans[tree.root].start;
        if !shown && n >= 7 && !tree.external_parent {
            shown = true;
            let on: HashSet<usize> = segs.iter().map(|s| s.0).collect();
            println!("  example trace ({n} spans):");
            print_tree(&tree, tree.root, 0, &on);
        }
    }
    let sum: u64 = blame.values().sum();
    assert_eq!(
        sum, total_ms,
        "per-service critical-path time adds up to total latency"
    );
    println!(
        "  critical-path blame over {sampled_traces} traces (ms of end-to-end latency attributed):"
    );
    for (svc, ms) in &blame {
        println!(
            "    {svc:10} {ms:7} ({:4.1}%)",
            *ms as f64 * 100.0 / total_ms as f64
        );
    }
    assert!(blame["frontend"] > 0 && blame["orders"] > 0 && blame["payments"] > 0);
}
