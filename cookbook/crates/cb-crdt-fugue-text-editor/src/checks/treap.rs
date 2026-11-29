//! The treap against a `Vec` oracle, and the check that local editing never walks the whole document.

use std::fmt::Write as _;

use crate::checks::random::Rng;
use crate::engine::{Engine, Id, Stick};
use crate::fugue::FugueDoc;
use crate::peer::Peer;
use crate::treap::Treap;

pub fn treap_vs_vec_oracle() -> String {
    let mut report = String::new();
    let mut rng = Rng::new(99);
    let (mut t, mut oracle): (Treap, Vec<(Id, bool)>) = (Treap::new(), vec![]);
    let mut handles = vec![];
    for k in 0..4000u64 {
        match rng.below(10) {
            0..=6 => {
                let pos = rng.below(oracle.len() + 1);
                let h = t.insert_at(pos, (1, k), 'x');
                oracle.insert(pos, ((1, k), false));
                handles.push((h, (1, k)));
            }
            _ if !oracle.is_empty() => {
                let i = rng.below(oracle.len());
                let h = t.by_total(i).unwrap();
                t.set_deleted(h);
                oracle[i].1 = true;
            }
            _ => {}
        }
        if k % 97 == 0 {
            assert_eq!(t.len_total(), oracle.len());
            let vis: Vec<Id> = oracle.iter().filter(|x| !x.1).map(|x| x.0).collect();
            assert_eq!(t.len_visible(), vis.len());
            for (j, id) in vis.iter().enumerate().step_by(7) {
                let h = t.by_visible(j).unwrap();
                assert_eq!(t.n[h as usize].id, *id);
                assert_eq!(t.rank_visible(h), j);
            }
            for (h, id) in handles.iter().step_by(11) {
                let pos = oracle.iter().position(|x| x.0 == *id).unwrap();
                assert_eq!(t.rank_total(*h), pos);
            }
        }
    }
    let order: Vec<Id> = t.in_order().iter().map(|h| t.n[*h as usize].id).collect();
    assert_eq!(order, oracle.iter().map(|x| x.0).collect::<Vec<_>>());
    writeln!(
        report,
        "  treap vs Vec oracle: 4000 random ops OK, height {} for {} nodes (log2 = {:.1})",
        t.height(),
        oracle.len(),
        (oracle.len() as f64).log2()
    )
    .unwrap();
    assert!(t.height() < 60);
    report
}

/// Typing, deleting, undo/redo, cursors and applying remote ops must use the order-statistic tree, never a walk over the whole document.
pub fn local_edits_do_not_scan() -> String {
    let mut report = String::new();
    let (mut a, mut b) = (Peer::<FugueDoc>::new(1), Peer::<FugueDoc>::new(2));
    a.type_text(0, &"lorem ipsum ".repeat(2000))
        .iter()
        .for_each(|o| b.receive(o));
    let (sa, sb) = (a.eng.full_scans.get(), b.eng.full_scans.get());
    let mut rng = Rng::new(11);
    for _ in 0..300 {
        let at = rng.below(a.eng.len() - 5);
        let mut ops = a.type_text(at, "hi");
        let cursor = a.eng.anchor_at(at, Stick::Right);
        ops.extend(a.delete_range(at, 3));
        ops.extend(a.undo_one());
        ops.extend(a.redo_one());
        assert!(a.eng.index_of(&cursor) <= a.eng.len());
        ops.iter().for_each(|o| b.receive(o));
    }
    assert_eq!(
        (a.eng.full_scans.get() - sa, b.eng.full_scans.get() - sb),
        (0, 0),
        "an editing path walked the whole document"
    );
    assert_eq!(a.eng.text(), b.eng.text());
    writeln!(report,
        "  1200 local edits + their remote application on a {}-char document: 0 full-document walks",
        a.eng.len()
    ).unwrap();
    report
}
