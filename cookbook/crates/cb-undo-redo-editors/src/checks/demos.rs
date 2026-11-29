//! The sharing demonstration, the undo-tree branching demo and the memory report. Each one asserts what it shows.

use std::sync::Arc;

use crate::Rng;
use crate::checks::workload::{gen_sequence, run_actions};
use crate::checks::{KINDS, make};
use crate::ops::{Editor, Op};
use crate::rope::{Node, build, leaves, rope_apply, unique_node_bytes};
use crate::tree::TreeEditor;

pub fn demo_sharing() {
    // a 2000-leaf document: chunks of 32 chars joined into a balanced rope
    let chunks: Vec<Arc<Node>> = (0..2000)
        .map(|i| Arc::new(Node::Leaf(format!("{:032}", i))))
        .collect();
    let doc = build(&chunks);
    let snapshot = doc.clone(); // the "undo entry": one pointer copy
    assert_eq!(Arc::strong_count(doc.as_ref().unwrap()), 2);

    let edited = rope_apply(
        &doc,
        &Op::Insert {
            pos: 31_990,
            text: "XYZ".into(),
        },
    );
    let mut before = vec![];
    leaves(doc.as_ref().unwrap(), &mut before);
    let mut after = vec![];
    leaves(edited.as_ref().unwrap(), &mut after);
    let shared = after
        .iter()
        .filter(|a| before.iter().any(|b| Arc::ptr_eq(a, b)))
        .count();
    println!(
        "one insert into a {}-leaf rope: {} of {} leaves are shared with the snapshot",
        before.len(),
        shared,
        after.len()
    );
    assert!(
        shared >= before.len() - 2,
        "only the leaf that was split may differ"
    );
    assert!(
        Arc::ptr_eq(&before[0], &after[0]) && Arc::ptr_eq(&before[1999], after.last().unwrap())
    );
    // an untouched leaf is now held by both versions (plus our two vectors, hence the offset)
    assert!(Arc::strong_count(&before[1000]) >= 2 + 2);
    let both = unique_node_bytes(&[&snapshot, &edited]);
    let one = unique_node_bytes(&[&snapshot]);
    println!(
        "memory of snapshot alone: {one} B; snapshot + edited version: {both} B (+{} B, {:.2}%)",
        both - one,
        (both - one) as f64 * 100.0 / one as f64
    );
    assert!(
        both - one < one / 20,
        "a second version must cost a small fraction of the first"
    );
}

pub fn memory_report() {
    // a 4000-char document and 3000 random actions: the same history, five very different bills
    let initial: String = (0..4000).map(|i| (b'a' + (i % 26) as u8) as char).collect();
    let mut rng = Rng::new(99);
    let (actions, expected) = gen_sequence(&mut rng, 3000, &initial);
    println!(
        "\nmemory per history entry ({} actions on a {}-char document):",
        actions.len(),
        initial.len()
    );
    println!(
        "{:<12} {:>8} {:>12} {:>14}",
        "design", "entries", "total bytes", "bytes/entry"
    );
    let mut per_entry = vec![];
    for kind in 0..KINDS {
        let mut ed = make(kind, &initial);
        run_actions(ed.as_mut(), &actions, &expected);
        let (n, bytes) = (ed.entries().max(1), ed.history_bytes());
        println!("{:<12} {:>8} {:>12} {:>14}", ed.name(), n, bytes, bytes / n);
        per_entry.push(bytes / n);
    }
    assert!(
        per_entry[1] > 4000,
        "memento pays the whole document per entry"
    );
    assert!(per_entry[0] < 200, "command entries are tiny");
    assert!(
        per_entry[2] * 3 < per_entry[1],
        "structural sharing beats whole-document copies"
    );
}

pub fn demo_tree_branching() {
    let mut t = TreeEditor::new("ab");
    t.edit(&Op::Insert {
        pos: 2,
        text: "c".into(),
    }); // abc
    t.undo(); // ab
    t.edit(&Op::Delete { pos: 0, len: 1 }); // b   <- a branch; a linear editor would have dropped "abc"
    assert_eq!(t.text(), "b");
    assert!(!t.redo(), "the new branch has nothing to redo");
    t.goto(1); // jump back to the "abc" state on the other branch
    assert_eq!(t.text(), "abc");
    t.goto(2);
    assert_eq!(t.text(), "b");
    println!(
        "undo tree: after undo + new edit both 'abc' and 'b' stay reachable (nodes: {})",
        t.nodes.len()
    );
}
