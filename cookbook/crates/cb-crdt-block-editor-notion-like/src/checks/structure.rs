//! Hand-written scenarios for the tree, undo and redo, and split and merge, with their documented concurrent outcomes.

use std::fmt::Write as _;

use crate::checks::convergence::check_tree_invariants;
use crate::checks::marks::{base_doc, html_of, pair, sync};
use crate::model::{Kind, MarkKind};
use crate::replica::Replica;
use crate::tree::Parent;

pub fn move_scenarios() -> String {
    let mut report = String::new();
    // Cycle: A moves X under Y, B moves Y under X, concurrently. Exactly one move is skipped, on every replica.
    let (mut a, mut b) = pair();
    let (_, x) = a.new_block(Parent::Root, 0, Kind::Bullet);
    let (_, y) = a.new_block(Parent::Root, 1, Kind::Bullet);
    sync(&mut a, &mut b);
    a.move_block(x, Parent::Block(y), 0);
    b.move_block(y, Parent::Block(x), 0);
    sync(&mut a, &mut b);
    check_tree_invariants(&a.doc);
    assert_eq!(a.doc.mv.tree, b.doc.mv.tree);
    let skipped = a.doc.mv.log.iter().filter(|e| !e.applied).count();
    assert_eq!(skipped, 1, "exactly one of the two cyclic moves is skipped");
    writeln!(
        report,
        "  concurrent cyclic moves: converged, tree acyclic, {skipped} move skipped"
    )
    .unwrap();
    // Duplicate-free: concurrent moves of the same block to different parents leave it under exactly ONE parent (the later stamp).
    let (mut a, mut b) = pair();
    let (_, p1) = a.new_block(Parent::Root, 0, Kind::Paragraph);
    let (_, p2) = a.new_block(Parent::Root, 1, Kind::Paragraph);
    let (_, c) = a.new_block(Parent::Root, 2, Kind::Paragraph);
    sync(&mut a, &mut b);
    a.move_block(c, Parent::Block(p1), 0);
    b.move_block(c, Parent::Block(p2), 0);
    sync(&mut a, &mut b);
    check_tree_invariants(&a.doc);
    let parents: Vec<Parent> = [Parent::Block(p1), Parent::Block(p2), Parent::Root]
        .into_iter()
        .filter(|p| a.doc.mv.children(*p).contains(&c))
        .collect();
    assert_eq!(
        parents.len(),
        1,
        "a moved block must have exactly one parent"
    );
    writeln!(
        report,
        "  concurrent moves of one block: exactly one parent wins ({:?})",
        parents[0]
    )
    .unwrap();
    // Concurrent inserts at the SAME sibling position must still leave room between the two new blocks.
    // (Without the per-op key suffix both replicas mint the same key and the third insert can never find a key between equal ones.)
    let (mut a, mut b) = pair();
    let (_, left) = a.new_block(Parent::Root, 0, Kind::Paragraph);
    let (_, right) = a.new_block(Parent::Root, 1, Kind::Paragraph);
    sync(&mut a, &mut b);
    let (_, from_a) = a.new_block(Parent::Root, 1, Kind::Paragraph);
    let (_, from_b) = b.new_block(Parent::Root, 1, Kind::Paragraph);
    sync(&mut a, &mut b);
    assert_ne!(
        a.doc.mv.tree[&from_a].1, a.doc.mv.tree[&from_b].1,
        "concurrently minted sibling keys must differ"
    );
    let (_, mid) = a.new_block(Parent::Root, 2, Kind::Paragraph);
    sync(&mut a, &mut b);
    let order = a.doc.mv.children(Parent::Root);
    assert_eq!(order.len(), 5);
    assert_eq!(
        (order[0], order[2], order[4]),
        (left, mid, right),
        "the third insert lands exactly between the two concurrent ones"
    );
    assert!(order[1] == from_a || order[1] == from_b);
    writeln!(
        report,
        "  concurrent inserts at one position: keys stay distinct, a later insert fits between them"
    )
    .unwrap();
    report
}

pub fn undo_scenario() -> String {
    let mut report = String::new();
    let mut r = Replica::new(1);
    let (_, a) = r.new_block(Parent::Root, 0, Kind::Bullet);
    let (_, b) = r.new_block(Parent::Root, 1, Kind::Bullet);
    let (_, c) = r.new_block(Parent::Root, 2, Kind::Paragraph);
    r.undo.clear();
    let snap = r.doc.render_md();
    r.move_block(c, Parent::Block(a), 0);
    r.set_kind(b, Kind::Heading(2));
    r.delete_block(a);
    assert_ne!(r.doc.render_md(), snap);
    for _ in 0..3 {
        r.undo_block_op();
    }
    assert_eq!(
        r.doc.mv.children(Parent::Root),
        vec![a, b, c],
        "undo restores structure"
    );
    assert_eq!(r.doc.kind(b), Kind::Bullet);
    for _ in 0..3 {
        r.redo_block_op();
    }
    assert_eq!(r.doc.mv.children(Parent::Trash), vec![a]);
    assert_eq!(r.doc.kind(b), Kind::Heading(2));
    writeln!(
        report,
        "  block-level undo/redo of move, kind change and delete OK"
    )
    .unwrap();
    report
}

pub fn split_merge_scenarios() -> String {
    let mut report = String::new();
    let (mut a, mut b, blk) = base_doc("Hello world");
    a.mark(blk, 6, 11, MarkKind::Bold, None, false);
    sync(&mut a, &mut b); // the split below depends causally on this mark: without it `b` must hold the split ops back
    let before = html_of(&a);
    let ops = a.split(blk, 6);
    ops.iter().for_each(|o| b.receive(o));
    assert!(b.pending.is_empty(), "split ops stuck in the causal buffer");
    assert_eq!(html_of(&a), html_of(&b));
    assert_eq!(a.doc.render_md(), "Hello \n**world**\n");
    // merge back: text and marks return to one block
    let nb = a.doc.mv.children(Parent::Root)[1];
    let ops = a.merge_into_prev(nb);
    ops.iter().for_each(|o| b.receive(o));
    assert_eq!(html_of(&a), before);
    assert_eq!(html_of(&b), before);
    // concurrent Enter at the same place: documented behaviour = two new blocks, no lost or reordered text, replicas agree
    let (mut a, mut b, blk) = base_doc("abcd");
    a.split(blk, 2);
    b.split(blk, 2);
    sync(&mut a, &mut b);
    writeln!(
        report,
        "  concurrent Enter at the same spot -> {:?}",
        a.doc.render_md()
    )
    .unwrap();
    assert_eq!(a.doc.render_md().lines().next(), Some("ab"));
    assert_eq!(a.doc.render_md(), "ab\ncd\ncd\n");
    // text typed INSIDE a tail that someone else is moving stays in the old block
    let (mut a, mut b, blk) = base_doc("abcd");
    a.split(blk, 2);
    b.insert_text(blk, 3, "X");
    sync(&mut a, &mut b);
    assert_eq!(a.doc.render_md(), "abX\ncd\n");
    // two users press Backspace on the same block: its text is appended twice
    let (mut a, mut b, blk) = base_doc("one");
    let (_, second) = a.new_block(Parent::Root, 1, Kind::Paragraph);
    a.insert_text(second, 0, "two");
    sync(&mut a, &mut b);
    a.merge_into_prev(second);
    b.merge_into_prev(second);
    sync(&mut a, &mut b);
    assert_eq!(
        a.doc
            .spans(blk)
            .iter()
            .map(|s| s.0.as_str())
            .collect::<String>(),
        "onetwotwo"
    );
    // Backspace on a block with nested children: the children move to the surviving block, after its own children
    let (mut a, mut b, first) = base_doc("first");
    let (_, second) = a.new_block(Parent::Root, 1, Kind::Paragraph);
    let (_, kid0) = a.new_block(Parent::Block(first), 0, Kind::Bullet);
    let (_, kid1) = a.new_block(Parent::Block(second), 0, Kind::Bullet);
    let (_, kid2) = a.new_block(Parent::Block(second), 1, Kind::Bullet);
    sync(&mut a, &mut b);
    a.merge_into_prev(second);
    sync(&mut a, &mut b);
    assert_eq!(
        a.doc.mv.children(Parent::Block(first)),
        vec![kid0, kid1, kid2],
        "merge must not hide nested blocks"
    );
    assert!([kid1, kid2].iter().all(|k| a.doc.is_live(*k)));
    // split and merge are an undo barrier: a structure-only undo of half a split would hide the moved text
    let mut r = Replica::new(1);
    let (_, blk) = r.new_block(Parent::Root, 0, Kind::Paragraph);
    r.insert_text(blk, 0, "abcd");
    r.split(blk, 2);
    assert!(r.undo_block_op().is_empty() && r.redo_block_op().is_empty());
    assert_eq!(r.doc.render_md(), "ab\ncd\n");
    writeln!(
        report,
        "  split/merge with marks and nested children OK; documented concurrent outcomes asserted"
    )
    .unwrap();
    report
}
