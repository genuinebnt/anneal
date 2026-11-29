//! The random histories (slot 0 is a long reader that pins the watermark), the scripted demo, and the big check:
//! 1000 histories through every combination of concurrency control, storage and GC, against the oracle.

use std::collections::HashMap;

use crate::checks::Rng;
use crate::engine::{Cc, Eng, GCS, Gc, Kind};
use crate::storage::{SCHEMES, Scheme};
use crate::visibility::visible;
use crate::{COLS, Row};

pub(crate) fn gen_ops(
    rng: &mut Rng,
    n: usize,
    slots: usize,
    keys: usize,
    write_pct: usize,
) -> Vec<(usize, Kind)> {
    (0..n)
        .map(|_| {
            let slot = rng.below(slots);
            let p = rng.below(1000);
            let k = rng.below(keys);
            let kind = if slot == 0 {
                // slot 0 is the long-running transaction: it mostly reads and almost never ends, pinning the watermark
                if p < 700 {
                    Kind::Read(k)
                } else if p < 992 {
                    Kind::Write(k, rng.below(COLS), rng.below(6) as i64)
                } else if p < 998 {
                    Kind::Commit
                } else {
                    Kind::Abort
                }
            } else if p < 1000 - write_pct * 10 - 150 {
                Kind::Read(k)
            } else if p < 1000 - 150 {
                Kind::Write(k, rng.below(COLS), rng.below(6) as i64)
            } else if p < 970 {
                Kind::Commit
            } else {
                Kind::Abort
            };
            (slot, kind)
        })
        .collect()
}

pub(crate) fn run(
    ops: &[(usize, Kind)],
    cc: Cc,
    gc: Gc,
    scheme: Scheme,
    keys: usize,
    slots: usize,
    paranoid: bool,
) -> Eng {
    let mut e = Eng::new(cc, gc, scheme, keys, slots, paranoid);
    for (i, &(slot, kind)) in ops.iter().enumerate() {
        e.step(slot, kind, i + 1);
    }
    e.finish();
    e
}

pub fn check_scripted() -> Vec<String> {
    let mut report = Vec::new();
    report.push("-- scripted: visibility, read-your-writes, transaction-table lookup, GC pinned by a long reader".to_string());
    let mut e = Eng::new(Cc::MvoccLite, Gc::Off, Scheme::Delta, 2, 3, true);
    e.begin(0); // long reader: snapshot 0
    e.begin(1);
    e.write(1, 0, 3, 77).unwrap();
    assert_eq!(
        e.read(1, 0).unwrap()[3],
        77,
        "read-your-writes from the workspace"
    );
    assert_eq!(
        e.read(0, 0).unwrap()[3],
        0,
        "the long reader does not see uncommitted data"
    );
    let cts = e.commit(1).unwrap();
    report.push(format!(
        "   T1 committed at ts {cts}; its versions carry Tx(id) until GC rewrites them (lookup via the transaction table)"
    ));
    assert_eq!(
        e.read(0, 0).unwrap()[3],
        0,
        "snapshot 0 still sees the old row (reconstructed from the undo record)"
    );
    e.begin(2);
    assert_eq!(e.read(2, 0).unwrap()[3], 77);
    let l = e.store.lookup(0, &mut |b, en| visible(&e.tt, 99, 0, b, en));
    report.push(format!(
        "   old snapshot needed {} steps (main row + 1 undo record)",
        l.steps
    ));
    assert_eq!(l.steps, 2);
    e.begin(1);
    for v in 0..5 {
        e.write(1, 1, 2, v).unwrap();
        e.commit(1).unwrap();
        e.begin(1);
    }
    e.collect(&[0, 1]);
    report.push(format!(
        "   after 5 more commits with the old reader pinned: {} versions kept for 2 keys (watermark {})",
        e.store.versions(),
        e.watermark()
    ));
    assert_eq!(
        e.store.versions(),
        2 + 1 + 5,
        "nothing needed by snapshot 0 may be dropped; key 1's chain is intact"
    );
    e.abort(0);
    e.abort(2); // T3 (snapshot 1) also pins key 1's versions until it ends
    e.collect(&[0, 1]);
    assert_eq!(
        e.store.versions(),
        2,
        "once the reader is gone old versions go: {}",
        e.store.versions()
    );
    report.push(format!(
        "   reader finished -> {} versions remain",
        e.store.versions()
    ));
    report
}

pub fn check_random_histories() -> Vec<String> {
    let mut report = Vec::new();
    report.push("-- 1000 random histories x 2 CC x 4 storages x 4 GC modes: oracle equality, trace equality, GC safety".to_string());
    let mut rng = Rng(0xfeed_beef_0123_4567);
    let (mut runs, mut commits, mut aborts, mut removed) = (0, 0u64, 0u64, 0u64);
    let mut per_cc: HashMap<Cc, (u64, u64)> = HashMap::new();
    for _ in 0..1000 {
        let ops = gen_ops(&mut rng, 250, 4, 12, 40);
        for cc in [Cc::Mvto, Cc::MvoccLite] {
            let mut reference: Option<Vec<(u8, Row)>> = None;
            for scheme in SCHEMES {
                for gc in GCS {
                    let e = run(&ops, cc, gc, scheme, 12, 4, true);
                    match &reference {
                        None => {
                            commits += e.st.commits;
                            aborts += e.st.aborts;
                            let t = per_cc.entry(cc).or_default();
                            *t = (t.0 + e.st.commits, t.1 + e.st.aborts);
                            reference = Some(e.trace.clone());
                        }
                        Some(r) => assert_eq!(
                            r, &e.trace,
                            "{cc:?} {scheme:?} {gc:?}: outcome trace differs from the first storage"
                        ),
                    }
                    removed += e.st.gc_removed;
                    runs += 1;
                }
            }
        }
    }
    report.push(format!(
        "   {runs} runs ok; MVTO commits/aborts {:?}, MVOCC-lite commits/aborts {:?}; versions reclaimed {removed}",
        per_cc[&Cc::Mvto],
        per_cc[&Cc::MvoccLite]
    ));
    assert!(commits > 5000 && aborts > 500 && removed > 0);
    let _ = (commits, aborts);
    report
}
