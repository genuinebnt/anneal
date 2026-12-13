//! Classic schedules driven by hand: SI lets them through, SSI stops them, and the checker agrees with both.

use ssi_serializable_snapshot_isolation::{Abort, Db, Mode, Status, check};

#[test]
fn write_skew_commits_under_si_and_is_stopped_by_ssi() {
    // The invariant "at least one doctor on call" (x and y are the doctors' off-duty lists): each reads both, then removes self.
    for mode in [Mode::Snapshot, Mode::Serializable] {
        let mut db = Db::new(mode);
        let (a, b) = (db.begin(), db.begin());
        db.read(a, 1).unwrap();
        db.read(a, 2).unwrap();
        db.read(b, 1).unwrap();
        db.read(b, 2).unwrap();
        db.append(a, 1, 10).unwrap();
        db.append(b, 2, 20).unwrap();
        let first = db.commit(a);
        let second = db.commit(b);
        let last = db.begin();
        db.read(last, 1).unwrap();
        db.read(last, 2).unwrap();
        db.commit(last).unwrap();
        let rep = check(&db.history());
        if mode == Mode::Snapshot {
            assert!(first.is_ok() && second.is_ok(), "SI commits both halves of the skew");
            assert_eq!(rep.names().into_iter().collect::<Vec<_>>(), vec!["G2"]);
        } else {
            assert!(first.is_ok());
            assert!(matches!(second, Err(Abort::Dangerous { .. })), "{second:?}");
            assert!(rep.valid(), "{:?}", rep.anomalies);
            assert_eq!(db.stats.ssi_aborts, 1);
        }
    }
}

#[test]
fn the_read_only_anomaly_needs_ssi_to_watch_a_read_only_transaction() {
    // Fekete, O'Neil and O'Neil 2004: a read-only transaction that sees a state no serial order explains.
    // T2 reads x and y and will write y. T1 writes x and commits. T3 (read-only) then reads x and y and commits. T2 writes y.
    for mode in [Mode::Snapshot, Mode::Serializable] {
        let mut db = Db::new(mode);
        let t2 = db.begin();
        db.read(t2, 1).unwrap();
        db.read(t2, 2).unwrap();
        let t1 = db.begin();
        db.append(t1, 1, 1).unwrap();
        db.commit(t1).unwrap();
        let t3 = db.begin();
        db.read(t3, 1).unwrap();
        db.read(t3, 2).unwrap();
        db.commit(t3).unwrap();
        let w = db.append(t2, 2, 2);
        let c = w.and_then(|_| db.commit(t2).map(|_| ()));
        let last = db.begin();
        db.read(last, 1).unwrap();
        db.read(last, 2).unwrap();
        db.commit(last).unwrap();
        let rep = check(&db.history());
        if mode == Mode::Snapshot {
            assert!(c.is_ok());
            assert!(rep.has("G2"), "{:?}", rep.anomalies);
        } else {
            assert!(matches!(c, Err(Abort::Dangerous { .. })), "{c:?}");
            assert_eq!(db.status(t2), Status::Aborted);
            assert!(rep.valid(), "{:?}", rep.anomalies);
        }
    }
}

#[test]
fn a_phantom_insert_into_a_scanned_range_is_a_conflict() {
    // Each scans a range the other then inserts into. No key either read exists, so only a RANGE mark can see the conflict.
    for mode in [Mode::Snapshot, Mode::Serializable] {
        let mut db = Db::new(mode);
        let (a, b) = (db.begin(), db.begin());
        db.scan(a, 0, 5).unwrap();
        db.scan(b, 5, 10).unwrap();
        db.append(a, 7, 1).unwrap();
        db.append(b, 2, 2).unwrap();
        let (ra, rb) = (db.commit(a), db.commit(b));
        match mode {
            Mode::Snapshot => assert!(ra.is_ok() && rb.is_ok()),
            _ => assert!(ra.is_ok() ^ rb.is_ok(), "exactly one is aborted: {ra:?} {rb:?}"),
        }
    }
}

#[test]
fn conflicting_writes_abort_the_second_writer_without_ssi_help() {
    let mut db = Db::new(Mode::Snapshot);
    let (a, b) = (db.begin(), db.begin());
    db.append(a, 1, 1).unwrap();
    assert_eq!(db.append(b, 1, 2), Err(Abort::WriteConflict), "a holds the write lock");
    db.commit(a).unwrap();
    let c = db.begin(); // began after a committed: no conflict
    db.append(c, 1, 3).unwrap();
    let d = db.begin();
    db.commit(c).unwrap();
    assert_eq!(db.append(d, 1, 4), Err(Abort::WriteConflict), "d's snapshot predates c's commit");
    assert_eq!(db.stats.write_conflicts, 2);
}

#[test]
fn non_conflicting_and_read_only_transactions_are_never_aborted_by_ssi() {
    let mut db = Db::new(Mode::Serializable);
    let (a, b, r) = (db.begin(), db.begin(), db.begin());
    db.append(a, 1, 1).unwrap();
    db.append(b, 2, 2).unwrap();
    db.read(r, 3).unwrap();
    db.commit(a).unwrap();
    db.commit(b).unwrap();
    db.commit(r).unwrap();
    assert_eq!(db.stats.ssi_aborts, 0);
    assert!(db.rw_edges().is_empty());
}

#[test]
fn read_committed_shows_read_skew() {
    let mut db = Db::new(Mode::ReadCommitted);
    let r = db.begin();
    assert_eq!(db.read(r, 1).unwrap(), vec![]);
    let w = db.begin();
    db.append(w, 1, 1).unwrap();
    db.append(w, 2, 2).unwrap();
    db.commit(w).unwrap();
    assert_eq!(db.read(r, 2).unwrap(), vec![2], "the second read sees the new commit");
    db.commit(r).unwrap();
    let last = db.begin();
    db.read(last, 1).unwrap();
    db.read(last, 2).unwrap();
    db.commit(last).unwrap();
    assert_eq!(check(&db.history()).names().into_iter().collect::<Vec<_>>(), vec!["G-single"]);
}
