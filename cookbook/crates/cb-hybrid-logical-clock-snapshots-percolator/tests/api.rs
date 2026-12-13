//! The public API, used the way a reader would use it: drive the Percolator store by hand, run a schedule through the
//! oracle, and execute Calvin's stored procedures.

use hybrid_logical_clock_snapshots_percolator::{
    Bug, Db, INITIAL, Key, Outcome, Request, Store, Ts, execute, initial_db, run_percolator,
    verify_percolator,
};

#[test]
fn a_two_row_transfer_by_hand() {
    let mut s = Store::new(2, Bug::None);
    let (from, to): (Key, Key) = (0, 1);
    let start: Ts = s.timestamp();
    let (a, b) = (s.read(from, start).unwrap(), s.read(to, start).unwrap());
    s.prewrite(from, a - 30, start, from).unwrap(); // the primary first
    s.prewrite(to, b + 30, start, from).unwrap();
    let commit = s.timestamp();
    assert!(s.commit_primary(from, start, commit), "the commit point");
    s.commit_secondary(to, start, commit);
    let later = s.timestamp();
    assert_eq!(
        (s.read(from, later).ok(), s.read(to, later).ok()),
        (Some(70), Some(130))
    );
    assert_eq!(
        s.snapshot_value(from, start),
        INITIAL,
        "an old snapshot still sees the old value"
    );
}

#[test]
fn the_oracle_passes_the_protocol_and_catches_a_bug() {
    assert!(
        (1..=20).all(|seed| verify_percolator(&mut run_percolator(seed, 4, Bug::None)).is_ok())
    );
    let caught = (1..=50)
        .filter(|&seed| {
            verify_percolator(&mut run_percolator(seed, 4, Bug::NoConflictCheck)).is_err()
        })
        .count();
    assert!(caught > 0, "a missing conflict check loses updates");
}

#[test]
fn calvin_procedures_are_deterministic() {
    let reqs = [
        Request::Transfer {
            from: 0,
            to: 1,
            amount: 40,
        },
        Request::Repoint { index: 0, to: 5 },
        Request::PayViaIndex {
            from: 1,
            index: 0,
            amount: 15,
            predicted: 5,
        },
        Request::Sum {
            keys: vec![0, 1, 5],
        },
    ];
    let (mut a, mut b): (Db, Db) = (initial_db(), initial_db());
    let run = |db: &mut _| reqs.iter().map(|r| execute(db, r)).collect::<Vec<_>>();
    assert_eq!(run(&mut a), run(&mut b));
    assert_eq!(a, b);
    assert_eq!(execute(&mut a, &reqs[3]), Outcome::Done(300));
}
