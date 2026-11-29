//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too. The binary runs the last two in a row on one generator; here each starts from the seed on its own.

use subquery_unnesting_decorrelation::checks::{self, Rng, SEED};

#[test]
fn the_count_fix_keeps_rows_whose_count_is_zero() {
    checks::demo_count_bug();
}

#[test]
fn not_in_with_a_null_is_unknown_and_the_not_exists_rewrite_is_wrong() {
    checks::demo_not_in();
}

#[test]
fn exists_and_left_lateral_unnest_to_the_same_rows() {
    checks::demo_exists_and_lateral();
}

#[test]
fn six_hundred_random_queries_unnest_to_the_naive_result() {
    checks::differential(&mut Rng::new(SEED));
}

#[test]
fn unnested_plans_process_fewer_rows_than_re_execution() {
    checks::scale_demo(&mut Rng::new(SEED));
}
