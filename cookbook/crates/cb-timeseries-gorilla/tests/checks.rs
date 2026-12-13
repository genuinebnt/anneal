//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too. The binary threads one generator through them; here each starts from the seed on its own, and one test repeats
//! the binary's exact run and pins the numbers it prints.

use timeseries_gorilla::checks::{self, Rng, SEED};

#[test]
fn bit_io_and_timestamp_buckets_cost_what_the_header_says() {
    checks::test_bit_io();
}

#[test]
fn chunks_reject_disorder_and_bad_headers() {
    checks::test_policies();
}

#[test]
fn simple8b_and_tag_columns_round_trip() {
    checks::test_simple8b_and_tags(&mut Rng::new(SEED));
}

#[test]
fn every_codec_round_trips_3000_random_series_bit_exact() {
    checks::test_round_trips(&mut Rng::new(SEED));
}

#[test]
fn the_table_shows_the_papers_headline_numbers() {
    checks::table(&mut Rng::new(SEED));
}

#[test]
fn the_binarys_run_prints_the_same_numbers() {
    let mut rng = Rng::new(SEED);
    checks::test_bit_io();
    checks::test_policies();
    assert_eq!(checks::test_simple8b_and_tags(&mut rng), (160_859, 9673));
    assert_eq!(
        checks::test_round_trips(&mut rng),
        (273_707, [1_387_515, 1_448_821, 1_479_671, 1_410_009])
    );
    assert_eq!(checks::table(&mut rng), (20_014, 374));
}
