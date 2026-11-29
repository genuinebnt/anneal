//! Small runs with fixed expectations: the HLC on a lagging clock, add-wins against remove-wins, the done register and
//! the counter, snapshots, and garbage collection racing an in-flight insert.

use std::fmt::Write as _;

use crate::checks::sim::Sim;
use crate::registers::{Hlc, Policy};
use crate::replica::Replica;
use crate::seq::{Fugue, Logoot, Rga, Seq};

pub fn add_wins_vs_remove_wins() -> String {
    let mut report = String::new();
    for (policy, expect_alive) in [(Policy::AddWins, true), (Policy::RemoveWins, false)] {
        let mut s = Sim::<Fugue>::new(1, 3, policy);
        let item = s.reps[0].add(0, "buy milk");
        s.drain();
        s.reps[1].delete(item); // replica 2 deletes ...
        s.reps[2].set_title(item, "buy oat milk"); // ... while replica 3 concurrently edits
        s.drain();
        s.assert_converged("add/remove");
        let alive = !s.reps[0].doc.view(policy).is_empty();
        writeln!(
            report,
            "  {policy:?}: concurrent delete + edit -> item {}",
            if alive {
                "SURVIVES (edit re-added it)"
            } else {
                "is DELETED"
            }
        )
        .unwrap();
        assert_eq!(alive, expect_alive);
    }
    report
}
pub fn done_register_and_counter() -> String {
    let mut report = String::new();
    let mut s = Sim::<Rga>::new(2, 2, Policy::AddWins);
    let item = s.reps[0].add(0, "ship it");
    s.drain();
    s.reps[0].set_done(item, true);
    s.reps[1].set_done(item, true); // both mark done concurrently
    s.drain();
    let done = s.reps[0].doc.view(Policy::AddWins)[0].done;
    writeln!(report,
        "  two concurrent 'done' toggles: done={done}, completion-event counter={} (events, not items!)",
        s.reps[0].doc.completions()
    ).unwrap();
    assert!(done);
    assert_eq!(s.reps[0].doc.completions(), 2);
    s.reps[0].set_done(item, false);
    s.reps[1].set_done(item, true);
    s.drain();
    writeln!(
        report,
        "  concurrent un-done vs done: multi-value register keeps both, read policy says done={}",
        s.reps[0].doc.view(Policy::AddWins)[0].done
    )
    .unwrap();
    assert!(s.reps[0].doc.view(Policy::AddWins)[0].done);
    s.assert_converged("done");
    report
}
pub fn hlc() -> String {
    let mut report = String::new();
    let mut fast = Hlc {
        rep: 1,
        ..Hlc::default()
    };
    let mut slow = Hlc {
        rep: 2,
        ..Hlc::default()
    };
    fast.tick(10_000);
    let sent = fast;
    slow.observe(sent, 100); // slow's wall clock is 9900 behind
    slow.tick(101);
    assert!(
        slow > sent,
        "a causally later event must have a bigger HLC even with a lagging wall clock"
    );
    writeln!(
        report,
        "  HLC: send={sent:?} -> later event on a lagging clock={slow:?} (still larger)"
    )
    .unwrap();
    report
}
/// The race that causal stability exists for: replica 1 purges X and collects garbage while replica 2, which has not seen the purge yet,
/// types right after X. If the tombstone were dropped early, the new node would arrive naming an origin that no longer exists.
fn gc_waits_for_stability<L: Seq>() {
    let mut s = Sim::<L>::new(4, 2, Policy::AddWins);
    let x = s.reps[0].add(0, "x");
    s.drain();
    s.reps[0].delete(x);
    s.drain();
    s.drain(); // second round: now every replica has REPORTED that it saw the delete
    s.reps[0].gc(false);
    assert_eq!(
        s.reps[0].purge_stable_dead(),
        1,
        "the delete is stable, so X can be purged from the list"
    );
    assert_eq!(
        s.reps[1].doc.list.visible(),
        vec![x],
        "replica 2 has not seen the purge"
    );
    let child = s.reps[1].add(1, "typed after x");
    assert_eq!(
        s.reps[0].gc(false),
        0,
        "{}: the purge is not stable yet, so the tombstone must be kept",
        L::NAME
    );
    s.drain();
    s.assert_converged("gc race");
    assert_eq!(
        s.reps[0].doc.list.visible(),
        vec![child],
        "{}: the concurrent insert must survive",
        L::NAME
    );
}

pub fn snapshot() -> String {
    let mut report = String::new();
    let mut s = Sim::<Fugue>::new(9, 3, Policy::AddWins);
    for _ in 0..80 {
        s.step();
    }
    s.drain();
    let bytes = s.reps[0].save();
    let loaded = Replica::<Fugue>::load(&bytes, 1, vec![2, 3], Policy::AddWins, 9).unwrap();
    assert_eq!(loaded.doc, s.reps[0].doc);
    assert_eq!(loaded.vv, s.reps[0].vv);
    let mut bad = bytes.clone();
    let mid = bad.len() / 2;
    bad[mid] ^= 0x40;
    assert!(
        Replica::<Fugue>::load(&bad, 1, vec![2, 3], Policy::AddWins, 9).is_err(),
        "corruption must be detected"
    );
    assert!(
        Replica::<Fugue>::load(&bytes[..bytes.len() - 7], 1, vec![2, 3], Policy::AddWins, 9)
            .is_err(),
        "truncation must be detected"
    );
    // restart replica 1 from its snapshot (everything was replicated), keep working, converge.
    s.reps[0] = loaded;
    for _ in 0..60 {
        s.step();
    }
    s.drain();
    s.assert_converged("after restart from snapshot");
    writeln!(
        report,
        "  snapshot: {} bytes for {} items; round trip, corruption and truncation checks OK",
        bytes.len(),
        s.reps[0].doc.items.len()
    )
    .unwrap();
    report
}

/// The garbage-collection race on all three list orderings.
pub fn gc_race() -> String {
    gc_waits_for_stability::<Rga>();
    gc_waits_for_stability::<Logoot>();
    gc_waits_for_stability::<Fugue>();
    "  tombstone kept until its purge is causally stable (RGA, Logoot, Fugue)\n".into()
}
