//! The convergence check: random schedules over 3 or 4 replicas. The tree must be sound in every intermediate state,
//! and after everything is delivered all replicas must hold the same tree, move log, blocks, Markdown and HTML.

use std::collections::BTreeSet;

use crate::checks::net::{Net, Rng};
use crate::doc::Doc;
use crate::tree::Parent;

pub(crate) fn check_tree_invariants(d: &Doc) {
    // sibling keys are distinct (outside the unordered Trash), so a later insert always finds room between two neighbours
    let mut keys = BTreeSet::new();
    for (parent, key) in d.mv.tree.values().filter(|v| v.0 != Parent::Trash) {
        assert!(
            keys.insert(key),
            "duplicate sibling key {key:?} under {parent:?}"
        );
    }
    // every block has exactly one parent (map) and following parents always reaches Root/Trash without a cycle
    for c in d.mv.tree.keys() {
        let (mut cur, mut steps) = (*c, 0);
        while let Some((Parent::Block(p), _)) = d.mv.tree.get(&cur) {
            cur = *p;
            steps += 1;
            assert!(
                steps <= d.mv.tree.len(),
                "cycle detected through block {c:?}"
            );
        }
    }
    let total: usize = [Parent::Root, Parent::Trash]
        .iter()
        .map(|p| d.mv.children(*p).len())
        .sum::<usize>()
        + d.mv
            .tree
            .keys()
            .map(|b| d.mv.children(Parent::Block(*b)).len())
            .sum::<usize>();
    assert_eq!(
        total,
        d.mv.tree.len(),
        "every block must appear under exactly one parent"
    );
}

fn schedule(seed: u64) -> usize {
    let mut rng = Rng::new(seed);
    let n = 3 + rng.below(2);
    let mut net = Net::new(n, seed ^ 0x55);
    for _ in 0..50 + rng.below(70) {
        let a = net.rng.below(n);
        match net.rng.below(100) {
            0..=62 => net.random_action(a),
            63..=87 => net.deliver_one(),
            _ => {
                net.side = if net.side.is_some() {
                    None
                } else {
                    Some((0..n).map(|_| net.rng.chance(50)).collect())
                }
            }
        }
        // the tree must be sound in EVERY intermediate state, not only after everything has arrived
        net.reps.iter().for_each(|r| check_tree_invariants(&r.doc));
    }
    net.flush();
    let r0 = &net.reps[0];
    for r in &net.reps {
        assert!(r.pending.is_empty(), "stuck ops (seed {seed})");
        check_tree_invariants(&r.doc);
        assert_eq!(
            r.doc.render_md(),
            r0.doc.render_md(),
            "markdown diverged (seed {seed})"
        );
        assert_eq!(
            r.doc.mv.tree, r0.doc.mv.tree,
            "trees diverged (seed {seed})"
        );
        assert_eq!(
            r.doc.mv.log, r0.doc.mv.log,
            "move logs diverged (seed {seed})"
        );
        // the whole replicated state, including tombstones, attributes and mark ops that the renderers might not show
        assert!(
            r.doc.blocks == r0.doc.blocks,
            "block content diverged (seed {seed})"
        );
        assert_eq!(
            r.doc.render_html(),
            r0.doc.render_html(),
            "html diverged (seed {seed})"
        );
    }
    net.reps.iter().map(|r| r.doc.mv.redone).sum()
}

/// Runs `n` random schedules (seeds 1, 14, 27, ...) and returns how many moves out-of-order arrivals undid and redid.
pub fn convergence(n: u64) -> usize {
    let mut redone = 0;
    for seed in 0..n {
        redone += schedule(seed * 13 + 1);
    }
    redone
}
