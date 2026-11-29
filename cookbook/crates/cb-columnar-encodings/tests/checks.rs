//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too. The binary runs them in a row on one generator; here each starts from the seed on its own. Timings are printed,
//! never asserted.

use columnar_encodings::checks::{self, Rng, SEED};

#[test]
fn bit_packing_works_at_every_width() {
    checks::bit_packing_edge_cases();
}

#[test]
fn a_row_store_and_a_column_store_sum_the_same() {
    checks::demo_layout();
}

#[test]
fn every_encoding_round_trips_and_its_size_estimate_is_exact() {
    checks::test_round_trips(&mut Rng::new(SEED));
}

#[test]
fn encoded_scans_equal_a_plain_scan() {
    checks::test_scans(&mut Rng::new(SEED));
}

#[test]
fn only_an_ordered_dictionary_answers_ranges() {
    checks::demo_dictionaries(&mut Rng::new(SEED));
}

#[test]
fn per_block_auto_choice_never_loses_to_a_fixed_encoding() {
    checks::size_table(&mut Rng::new(SEED));
}

#[test]
fn zone_maps_prune_sorted_data_and_not_random_data() {
    checks::demo_scan_speed(&mut Rng::new(SEED));
}
