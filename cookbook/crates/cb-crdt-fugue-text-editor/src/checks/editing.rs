//! Undo and redo for one user and for several, and the diff adapter's minimality, on both engines.

use std::fmt::Write as _;

use crate::checks::random::{Rng, WORDS};
use crate::diff::lcs_len;
use crate::engine::{Engine, Id};
use crate::fugue::FugueDoc;
use crate::peer::Peer;
use crate::yata::Yata;

fn undo_redo_checks<E: Engine>() {
    let mut rng = Rng::new(17);
    for seed in 0..200u64 {
        let mut p = Peer::<E>::new(1);
        let mut rng2 = Rng::new(seed + 1000);
        for _ in 0..(5 + rng2.below(15)) {
            let len = p.eng.len();
            if len > 2 && rng2.chance(35) {
                p.delete_range(rng2.below(len - 1), 1);
            } else {
                p.type_text(rng2.below(len + 1), WORDS[rng2.below(WORDS.len())]);
            }
        }
        let final_text = p.eng.text();
        let steps = p.undo.len();
        for _ in 0..steps {
            p.undo_one();
        }
        assert_eq!(
            p.eng.text(),
            "",
            "{}: undoing everything must restore the empty doc (seed {seed})",
            E::NAME
        );
        for _ in 0..steps {
            p.redo_one();
        }
        assert_eq!(
            p.eng.text(),
            final_text,
            "{}: redo must restore the final text (seed {seed})",
            E::NAME
        );
    }
    // multi-user: A only inserts; B edits concurrently; A undoes everything it did; none of A's characters survive, B's untouched ones do.
    for seed in 0..200u64 {
        let mut rng = Rng::new(seed + 7);
        let (mut a, mut b) = (Peer::<E>::new(1), Peer::<E>::new(2));
        let base = b.type_text(0, "BASE TEXT");
        base.iter().for_each(|o| a.receive(o));
        let (mut to_a, mut to_b) = (vec![], vec![]);
        for _ in 0..6 {
            let i = rng.below(a.eng.len() + 1);
            to_b.extend(a.type_text(i, "aa"));
            let l = b.eng.len();
            if rng.chance(50) && l > 3 {
                to_a.extend(b.delete_range(rng.below(l - 2), 2));
            } else {
                to_a.extend(b.type_text(rng.below(l + 1), "bb"));
            }
        }
        to_a.iter().for_each(|o| a.receive(o));
        to_b.iter().for_each(|o| b.receive(o));
        assert_eq!(a.eng.text(), b.eng.text());
        let b_alive_before: Vec<Id> = a
            .eng
            .visible_ids()
            .into_iter()
            .filter(|i| i.0 == 2)
            .collect();
        let mut undo_ops = vec![];
        while !a.undo.is_empty() {
            undo_ops.extend(a.undo_one());
        }
        undo_ops.iter().for_each(|o| b.receive(o));
        assert_eq!(a.eng.text(), b.eng.text());
        let after = a.eng.visible_ids();
        assert!(
            after.iter().all(|i| i.0 == 2),
            "{}: one of A's chars survived its own undo",
            E::NAME
        );
        assert_eq!(
            after,
            b_alive_before,
            "{}: B's characters must be untouched by A's undo",
            E::NAME
        );
    }
    let _ = rng.below(2);
}

fn diff_checks<E: Engine>(report: &mut String) {
    let mut rng = Rng::new(3);
    let alphabet = ['a', 'b', 'c', 'd'];
    let mut total_ops = 0;
    for _ in 0..500 {
        let mk = |rng: &mut Rng| -> String {
            (0..rng.below(14)).map(|_| alphabet[rng.below(4)]).collect()
        };
        let (old, new) = (mk(&mut rng), mk(&mut rng));
        let mut p = Peer::<E>::new(1);
        p.type_text(0, &old);
        let ops = p.set_text(&new);
        assert_eq!(
            p.eng.text(),
            new,
            "{}: diff adapter produced the wrong text",
            E::NAME
        );
        let (o, n): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
        assert_eq!(
            ops.len(),
            o.len() + n.len() - 2 * lcs_len(&o, &n),
            "diff must be minimal"
        );
        total_ops += ops.len();
    }
    writeln!(report,
        "  {}: 500 random string pairs -> text equal and op count == |old|+|new|-2*LCS ({total_ops} ops)",
        E::NAME
    ).unwrap();
}

/// Undo-all and redo-all for one user, and "undo only my characters" for two, on both engines.
pub fn undo_redo() -> String {
    undo_redo_checks::<FugueDoc>();
    undo_redo_checks::<Yata>();
    "  single-user undo-all/redo-all and multi-user 'undo only my chars' OK on both engines\n"
        .into()
}

/// The diff adapter on 500 random string pairs, on both engines.
pub fn diff_adapter() -> String {
    let mut report = String::new();
    diff_checks::<FugueDoc>(&mut report);
    diff_checks::<Yata>(&mut report);
    report
}
