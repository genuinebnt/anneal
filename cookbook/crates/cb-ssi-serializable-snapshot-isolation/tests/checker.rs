//! The checker on hand-built histories: one per anomaly name, plus histories it must accept.

use ssi_serializable_snapshot_isolation::Op::{Append as A, Read as R};
use ssi_serializable_snapshot_isolation::{Op, TxnRecord, check};

fn t(id: usize, ok: bool, ops: Vec<Op>) -> TxnRecord {
    TxnRecord { id, ok, ops }
}

fn names(h: &[TxnRecord]) -> Vec<&'static str> {
    check(h).names().into_iter().collect()
}

#[test]
fn a_serial_history_is_valid() {
    let h = [t(0, true, vec![A(1, 10), A(2, 20)]), t(1, true, vec![R(1, vec![10]), A(1, 11)]), t(2, true, vec![R(1, vec![10, 11]), R(2, vec![20])])];
    let r = check(&h);
    assert!(r.valid(), "{:?}", r.anomalies);
    assert_eq!((r.ww, r.wr), (1, 3));
}

#[test]
fn g0_write_cycle() {
    // x was written 1 then 2, y was written 2 then 1: the two writers each precede the other.
    let h = [t(0, true, vec![A(1, 1), A(2, 1)]), t(1, true, vec![A(1, 2), A(2, 2)]), t(2, true, vec![R(1, vec![1, 2]), R(2, vec![2, 1])])];
    assert!(check(&h).has("G0"), "{:?}", names(&h));
}

#[test]
fn g1a_aborted_read_and_g1b_intermediate_read() {
    let a = [t(0, false, vec![A(1, 1)]), t(1, true, vec![R(1, vec![1])])];
    assert_eq!(names(&a), vec!["G1a"]);
    let b = [t(0, true, vec![A(1, 1), A(1, 2)]), t(1, true, vec![R(1, vec![1])]), t(2, true, vec![R(1, vec![1, 2])])];
    assert!(check(&b).has("G1b"), "{:?}", names(&b));
}

#[test]
fn g1c_circular_information_flow() {
    let h = [t(0, true, vec![A(1, 1), R(2, vec![2])]), t(1, true, vec![A(2, 2), R(1, vec![1])])];
    assert!(check(&h).has("G1c"), "{:?}", names(&h));
}

#[test]
fn g_single_read_skew() {
    // T0 reads x before T1 wrote it and y after: no single point in time shows both.
    let h = [t(0, true, vec![R(1, vec![]), R(2, vec![2])]), t(1, true, vec![A(1, 1), A(2, 2)]), t(2, true, vec![R(1, vec![1]), R(2, vec![2])])];
    assert_eq!(names(&h), vec!["G-single"]);
}

#[test]
fn g2_write_skew() {
    let h = [
        t(0, true, vec![R(1, vec![]), A(2, 1)]),
        t(1, true, vec![R(2, vec![]), A(1, 2)]),
        t(2, true, vec![R(1, vec![2]), R(2, vec![1])]),
    ];
    assert_eq!(names(&h), vec!["G2"]);
}

#[test]
fn impossible_histories_are_named() {
    let incompatible = [t(0, true, vec![A(1, 1), A(1, 2)]), t(1, true, vec![R(1, vec![1, 2])]), t(2, true, vec![R(1, vec![2, 1])])];
    assert!(check(&incompatible).has("incompatible-order"));
    let internal = [t(0, true, vec![A(1, 1), R(1, vec![])])];
    assert!(check(&internal).has("internal"));
}

#[test]
fn a_cycle_through_an_aborted_transaction_is_not_reported() {
    let h = [t(0, true, vec![R(1, vec![])]), t(1, false, vec![A(1, 1), R(2, vec![])]), t(2, true, vec![A(2, 2), R(1, vec![])])];
    assert!(check(&h).valid(), "{:?}", names(&h));
}

#[test]
fn the_readme_inference_example() {
    let base = |read_y: Vec<u64>| {
        vec![
            t(0, true, vec![A(1, 1)]),
            t(1, true, vec![A(1, 2), A(2, 3)]),
            t(2, true, vec![R(1, vec![1, 2]), R(2, read_y)]),
            t(3, true, vec![R(2, vec![3])]), // a later reader reveals y's version order
        ]
    };
    let ok = check(&base(vec![3]));
    assert!(ok.valid(), "{:?}", ok.anomalies);
    assert_eq!((ok.ww, ok.wr, ok.rw), (1, 2, 0));
    let skew = check(&base(vec![]));
    assert_eq!(skew.names().into_iter().collect::<Vec<_>>(), vec!["G-single"]);
}
