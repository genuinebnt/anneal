//! Cursor anchors against a linear scan, stickiness at an edge, deleted anchors, and selections that hug their text.

use std::fmt::Write as _;

use crate::checks::random::{Rng, random_action};
use crate::engine::{Engine, Id, Stick};
use crate::fugue::FugueDoc;
use crate::peer::Peer;

pub fn cursor_stability() -> String {
    let mut report = String::new();
    // Differential test of anchors: index_of must equal a linear scan over the full (tombstone-inclusive) order.
    let mut rng = Rng::new(5);
    for seed in 0..300u64 {
        let mut me = Peer::<FugueDoc>::new(1);
        let mut other = Peer::<FugueDoc>::new(2);
        let init = me.type_text(0, "the quick brown fox");
        init.iter().for_each(|o| other.receive(o));
        let at = rng.below(me.eng.len() + 1);
        let stick = if rng.chance(50) {
            Stick::Left
        } else {
            Stick::Right
        };
        let anchor = me.eng.anchor_at(at, stick);
        for _ in 0..8 {
            let ops = random_action(&mut other, &mut rng);
            ops.iter().for_each(|o| me.receive(o));
        }
        let idx = me.eng.index_of(&anchor);
        // oracle: walk the total order
        let order: Vec<(Id, bool)> = me
            .eng
            .tp
            .in_order()
            .iter()
            .map(|h| (me.eng.tp.n[*h as usize].id, me.eng.tp.n[*h as usize].del))
            .collect();
        let expect = match (anchor.id, stick) {
            (None, Stick::Left) => 0,
            (None, Stick::Right) => me.eng.len(),
            (Some(id), s) => {
                let p = order.iter().position(|x| x.0 == id).unwrap();
                order[..if s == Stick::Left { p + 1 } else { p }]
                    .iter()
                    .filter(|x| !x.1)
                    .count()
            }
        };
        assert_eq!(idx, expect, "seed {seed}");
        // intention: a live anchor character still sits on the cursor's side
        if let (Some(id), Stick::Left) = (anchor.id, stick) {
            let ids = me.eng.visible_ids();
            if let Some(p) = ids.iter().position(|x| *x == id) {
                assert_eq!(idx, p + 1);
            }
        }
    }
    // Stickiness decides which neighbour a cursor follows when remote text lands exactly on it.
    let (mut a, mut b) = (Peer::<FugueDoc>::new(1), Peer::<FugueDoc>::new(2));
    a.type_text(0, "ab").iter().for_each(|o| b.receive(o));
    let (left, right) = (
        a.eng.anchor_at(1, Stick::Left),
        a.eng.anchor_at(1, Stick::Right),
    );
    b.type_text(1, "ZZ").iter().for_each(|o| a.receive(o));
    writeln!(report,
        "  cursor between a|b after remote 'ZZ' typed there: left-sticky at {}, right-sticky at {} of {:?}",
        a.eng.index_of(&left),
        a.eng.index_of(&right),
        a.eng.text()
    ).unwrap();
    assert_eq!(
        (a.eng.index_of(&left), a.eng.index_of(&right)),
        (1, 3),
        "left sticks to 'a', right sticks to 'b'"
    );
    // A cursor whose anchor char was deleted collapses to the gap.
    a.delete_range(1, 2);
    assert_eq!(a.eng.index_of(&left), 1);
    assert_eq!(a.eng.index_of(&right), 1);
    // A selection is two anchors. Hugging the selected chars (start sticks right, end sticks left): text typed at either edge stays
    // outside, text typed inside joins, and edits elsewhere only shift it.
    let (mut a, mut b) = (Peer::<FugueDoc>::new(1), Peer::<FugueDoc>::new(2));
    a.type_text(0, "the quick fox")
        .iter()
        .for_each(|o| b.receive(o));
    let sel = (
        a.eng.anchor_at(4, Stick::Right),
        a.eng.anchor_at(9, Stick::Left),
    ); // "quick"
    for (at, text) in [(0, ">> "), (7, "very "), (17, "!"), (12, "??")] {
        b.type_text(at, text).iter().for_each(|o| a.receive(o));
    }
    let (from, to) = (a.eng.index_of(&sel.0), a.eng.index_of(&sel.1));
    let selected: String = a.eng.text().chars().skip(from).take(to - from).collect();
    writeln!(
        report,
        "  selection of \"quick\" after remote edits: {selected:?} inside {:?}",
        a.eng.text()
    )
    .unwrap();
    assert_eq!(a.eng.text(), ">> the very ??quick! fox");
    assert_eq!(selected, "quick");
    b.type_text(from + 2, "--")
        .iter()
        .for_each(|o| a.receive(o)); // inside the selection
    let (from, to) = (a.eng.index_of(&sel.0), a.eng.index_of(&sel.1));
    assert_eq!(
        a.eng
            .text()
            .chars()
            .skip(from)
            .take(to - from)
            .collect::<String>(),
        "qu--ick"
    );
    writeln!(report,
        "  300 random anchor checks vs linear oracle OK; deleted-range cursors collapse to the gap; selections hug their text"
    ).unwrap();
    report
}
