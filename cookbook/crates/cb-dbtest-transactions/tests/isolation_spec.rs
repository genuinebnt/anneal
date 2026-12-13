//! Shape 1: an isolation tester. A scenario is a few sessions of a few steps. The tester runs EVERY interleaving, on every
//! isolation level, and records which anomalies appeared in any of them. Because it is exhaustive, "never" means never,
//! for this scenario. The expected table is the specification of the isolation levels, written as a test.
use dbtest_transactions::{Session, Step::*, explore, interleavings};
use ssi_serializable_snapshot_isolation::Mode::{self, *};

fn names(o: &dbtest_transactions::Outcome) -> Vec<&'static str> {
    o.anomalies.iter().copied().collect()
}

const X: u64 = 0;
const Y: u64 = 1;

/// Two doctors on call (x, y). Each checks that the other is on call, then goes off call by appending to their own row.
/// Neither writes what the other writes, so snapshot isolation sees no conflict: the classic write skew.
fn write_skew() -> Vec<Session> {
    vec![
        Session { name: "alice", steps: vec![Read(Y), Append(X, 1), Commit] },
        Session { name: "bob", steps: vec![Read(X), Append(Y, 2), Commit] },
    ]
}

/// Read skew: a reader reads x, a writer updates x and y together, the reader reads y. It sees half of the writer's work.
fn read_skew() -> Vec<Session> {
    vec![
        Session { name: "reader", steps: vec![Read(X), Read(Y), Commit] },
        Session { name: "writer", steps: vec![Append(X, 1), Append(Y, 1), Commit] },
    ]
}

/// Phantom: one session scans a range and acts on its emptiness; another inserts into the range.
fn phantom() -> Vec<Session> {
    vec![
        Session { name: "scanner", steps: vec![Scan(0, 3), Append(5, 1), Commit] },
        Session { name: "inserter", steps: vec![Read(5), Append(1, 2), Commit] },
    ]
}

/// A transaction that writes and then aborts: nobody may ever observe its write (G1a, aborted read).
fn aborted_write() -> Vec<Session> {
    vec![
        Session { name: "writer", steps: vec![Append(X, 9), Abort] },
        Session { name: "reader", steps: vec![Read(X), Read(X), Commit] },
    ]
}

/// Two transactions appending to the same key. Each reads first, so each takes its snapshot BEFORE the other commits:
/// that is what makes "first committer wins" (not just a write lock) necessary. Without the read, a session's snapshot is
/// taken at its first write and the interleavings that test the commit-time check do not exist.
fn write_write() -> Vec<Session> {
    vec![
        Session { name: "a", steps: vec![Read(X), Append(X, 1), Commit] },
        Session { name: "b", steps: vec![Read(X), Append(X, 2), Commit] },
    ]
}

#[test]
fn the_number_of_interleavings_is_a_multinomial() {
    // 3 steps and 3 steps: C(6,3) = 20; 3, 3 and 2: 8! / (3! 3! 2!) = 560. Counting them is the first test of the tester.
    assert_eq!(interleavings(&[3, 3]).len(), 20);
    assert_eq!(interleavings(&[3, 3, 2]).len(), 560);
    // every merge keeps each session's own order, and no merge repeats
    let all = interleavings(&[2, 2]);
    assert_eq!(all.iter().collect::<std::collections::BTreeSet<_>>().len(), all.len());
}

#[test]
fn write_skew_is_allowed_by_snapshot_isolation_and_forbidden_by_serializable() {
    let s = write_skew();
    let rc = explore(ReadCommitted, &s, 2);
    let si = explore(Snapshot, &s, 2);
    let ser = explore(Serializable, &s, 2);
    assert_eq!(rc.interleavings, 20);
    assert!(si.anomalies.contains("G2"), "snapshot isolation must show write skew in some interleaving: {si:?}");
    assert!(rc.anomalies.contains("G2"));
    assert!(ser.anomalies.is_empty(), "SERIALIZABLE showed {:?}", names(&ser));
    // the price: SSI aborts in the interleavings that overlap, and only those
    assert!(ser.with_aborts > 0 && ser.all_committed > 0, "SSI should abort the overlapping runs and let the serial ones commit: {ser:?}");
    // snapshot isolation commits everything here; that is why it is fast, and why it is wrong
    assert_eq!(si.with_aborts, 0);
}

#[test]
fn read_skew_is_forbidden_from_snapshot_isolation_upward() {
    let s = read_skew();
    let rc = explore(ReadCommitted, &s, 2);
    assert!(rc.anomalies.contains("G-single"), "READ COMMITTED must show read skew: {rc:?}");
    for mode in [Snapshot, Serializable] {
        let o = explore(mode, &s, 2);
        assert!(o.anomalies.is_empty(), "{mode:?} showed {:?}", names(&o));
    }
}

#[test]
fn phantoms_need_range_tracking() {
    let s = phantom();
    let si = explore(Snapshot, &s, 6);
    let ser = explore(Serializable, &s, 6);
    assert!(si.anomalies.contains("G2"), "SI should allow the phantom skew: {si:?}");
    assert!(ser.anomalies.is_empty(), "SSI with range marks must forbid it: {:?}", names(&ser));
}

#[test]
fn nobody_reads_an_aborted_write_at_any_level() {
    for mode in [ReadCommitted, Snapshot, Serializable] {
        let o = explore(mode, &aborted_write(), 2);
        assert!(!o.anomalies.contains("G1a"), "{mode:?}: an aborted write was read");
        assert!(o.anomalies.is_empty(), "{mode:?}: {:?}", names(&o));
    }
}

#[test]
fn concurrent_writes_to_one_key_never_both_win_under_snapshot_isolation() {
    for mode in [Snapshot, Serializable] {
        let o = explore(mode, &write_write(), 1);
        assert!(o.with_aborts > 0, "{mode:?}: first-committer-wins never fired");
        assert!(o.anomalies.is_empty(), "{mode:?}: {:?}", names(&o));
    }
}

#[test]
fn the_hierarchy_is_monotone() {
    // A stronger level must show a SUBSET of the weaker level's anomalies, on every scenario.
    let levels: [Mode; 3] = [ReadCommitted, Snapshot, Serializable];
    for (name, s, keys) in [("write skew", write_skew(), 2), ("read skew", read_skew(), 2), ("phantom", phantom(), 6), ("ww", write_write(), 1)] {
        let sets: Vec<_> = levels.iter().map(|m| explore(*m, &s, keys).anomalies).collect();
        assert!(sets[1].is_subset(&sets[0]) || sets[1].is_empty(), "{name}: SI shows anomalies RC does not: {sets:?}");
        assert!(sets[2].is_empty(), "{name}: SERIALIZABLE showed {:?}", sets[2]);
    }
}
