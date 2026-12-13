//! Bytes per typed character in the naive and the run-length wire forms, and the size of a treap node.

use std::fmt::Write as _;

use crate::checks::random::Rng;
use crate::engine::{Engine, Op};
use crate::fugue::FugueDoc;
use crate::peer::Peer;
use crate::treap::TN;
use crate::wire::{batch_runs, compact_deletes, expand_run, naive_bytes, rle_bytes};

pub fn overhead_report() -> String {
    let mut report = String::new();
    let mut p = Peer::<FugueDoc>::new(1);
    let mut rng = Rng::new(1);
    let mut ops = vec![];
    let sentence = "collaborative editing needs identifiers for every character ";
    for _ in 0..40 {
        let at = p.eng.len();
        ops.extend(p.type_text(at, sentence)); // a typing burst
        if rng.chance(40) && p.eng.len() > 10 {
            let i = rng.below(p.eng.len() - 5);
            ops.extend(p.delete_range(i, 4)); // a backspace-ish deletion
        }
    }
    let typed = ops.iter().filter(|o| matches!(o, Op::Ins { .. })).count();
    let runs = batch_runs(&ops);
    let back: Vec<Op> = runs.iter().flat_map(expand_run).collect();
    let ins_only: Vec<Op> = ops
        .iter()
        .filter(|o| matches!(o, Op::Ins { .. }))
        .cloned()
        .collect();
    assert_eq!(back, ins_only, "run batching must be lossless");
    let (nb, rb) = (naive_bytes(&ops), rle_bytes(&ops));
    writeln!(report,
        "  {typed} typed chars -> naive: {} ops, {nb} bytes ({:.2} B/char); run-length: {} runs, {rb} bytes ({:.2} B/char); ratio {:.1}x",
        ops.len(),
        nb as f64 / typed as f64,
        runs.len()
            + compact_deletes(
                &ops.iter()
                    .filter_map(|o| if let Op::Del { target } = o {
                        Some(*target)
                    } else {
                        None
                    })
                    .collect::<Vec<_>>()
            )
            .len(),
        rb as f64 / typed as f64,
        nb as f64 / rb as f64
    ).unwrap();
    assert!(
        rb * 3 < nb,
        "RLE must be several times smaller for typing bursts"
    );
    writeln!(report,
        "  in-memory: {} bytes per treap node (id, links, counts, char) before any run-based storage",
        std::mem::size_of::<TN>()
    ).unwrap();
    let dels = compact_deletes(&[(1, 5), (1, 6), (1, 7), (2, 1), (1, 9)]);
    assert_eq!(dels, vec![(1, 5, 3), (1, 9, 1), (2, 1, 1)]);
    report
}
