//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too. The binary runs them in a row on one generator; here each starts from the seed on its own.

use asof_joins_gap_filling::checks::{self, Rng, SEED};

#[test]
fn asof_merge_and_binary_search_match_the_oracle() {
    checks::test_asof(&mut Rng::new(SEED));
}

#[test]
fn window_and_interval_joins_match_their_oracles() {
    checks::test_window_and_interval(&mut Rng::new(SEED));
}

#[test]
fn every_fill_rule_matches_the_oracle() {
    checks::test_resample(&mut Rng::new(SEED));
}

#[test]
fn order_and_duplicate_policies_hold() {
    checks::test_policies(&mut Rng::new(SEED));
}

#[test]
fn a_larger_tolerance_only_adds_matches() {
    checks::test_tolerance_table(&mut Rng::new(SEED));
}

#[test]
fn civil_dates_dst_gaps_folds_and_local_days_are_exact() {
    checks::test_time_zones();
}
