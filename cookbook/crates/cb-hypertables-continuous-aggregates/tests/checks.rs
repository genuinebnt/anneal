//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too. The binary runs the first two in a row on one generator; here each starts from the seed on its own.

use hypertables_continuous_aggregates::checks::{self, Rng, SEED};

#[test]
fn gapfill_matches_the_oracle_with_every_fill_rule() {
    checks::test_gapfill(&mut Rng::new(SEED));
}

#[test]
fn chunk_exclusion_compression_and_retention_on_a_fixed_dataset() {
    checks::demo_pruning_and_compression(&mut Rng::new(SEED));
}

#[test]
fn a_late_row_invalidates_and_the_rollup_survives_retention() {
    checks::demo_cagg();
}

#[test]
fn two_thousand_random_workloads_match_the_oracle() {
    checks::random_workloads(2000);
}
