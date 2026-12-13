//! Every self-check of the capstone, one test each. The checks live in `src/checks/`, because the binary runs them
//! too. The binary draws its random input from one generator in a fixed order; here each test starts its own from
//! the same seed, so a test sees other random data than the binary does, but always the same data.

use mini_vector_database::Rng;
use mini_vector_database::checks;

fn rng() -> Rng {
    Rng::new(877)
}

#[test]
fn bitmaps_match_btreeset() {
    checks::test_bitmap(&mut rng());
}

#[test]
fn filters_round_trip_and_bad_input_is_rejected() {
    checks::test_filter_language(&mut rng());
}

#[test]
fn a_log_cut_at_every_byte_recovers_the_acknowledged_prefix() {
    checks::test_wal_cuts(&mut rng());
}

#[test]
fn the_model_test_agrees_with_a_brute_force_oracle() {
    checks::model_tests();
}

#[test]
fn a_larger_collection_keeps_recall_and_uses_every_plan() {
    checks::large_collection(&mut rng());
}

#[test]
fn hostile_snapshots_never_panic() {
    checks::test_hostile_snapshots(&mut rng());
}

#[test]
fn readers_never_see_torn_stale_or_deleted_rows() {
    for pass in 0..5 {
        checks::stress_pass(pass);
    }
}

#[test]
fn the_scripted_session_gives_the_expected_replies() {
    checks::scripted_session();
}
