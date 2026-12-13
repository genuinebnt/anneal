//! Shape 1: model + structural checker after every operation, with a shrinker.
use dbtest_indexes::{IxOp, run_btree};
use dbtest_kit::run_model;

#[test]
fn disk_btree_matches_a_map_and_stays_well_formed() {
    if let Err(f) = run_model::<IxOp>(0..300, 150, run_btree) {
        panic!("seed {}: shrank {} -> {} ops {:#?}\n{}", f.seed, f.original_len, f.minimal.len(), f.minimal, f.message);
    }
}

#[test]
fn a_shrunk_failure_becomes_a_named_test() {
    // The shape of the sequences that reach a merge with a root change: grow to height 3, then remove everything.
    let mut ops: Vec<IxOp> = (0..30).map(|k| IxOp::Insert(k, k)).collect();
    ops.extend((0..30).map(IxOp::Remove));
    ops.push(IxOp::Get(5));
    run_btree(&ops).unwrap();
}
