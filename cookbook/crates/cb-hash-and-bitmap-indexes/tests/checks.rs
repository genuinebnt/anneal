//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the binary runs them too.
//! The binary passes one generator from check to check; here each test starts its own from the same seed, so the
//! data differ from the binary's but every assertion must hold all the same. The last test runs all six on one
//! generator, exactly as the binary does.

use hash_and_bitmap_indexes::{Rng, SEED, checks};

#[test]
fn extendible_hashing_matches_hashmap_through_growth_and_drain() {
    checks::check_extendible(&mut Rng::new(SEED));
}

#[test]
fn linear_hashing_matches_hashmap_through_growth_and_drain() {
    checks::check_linear(&mut Rng::new(SEED));
}

#[test]
fn both_hash_indexes_settle_near_the_classic_utilisation() {
    checks::check_growth(&mut Rng::new(SEED));
}

#[test]
fn compressed_bitmap_operations_match_position_lists() {
    checks::check_wah(&mut Rng::new(SEED));
}

#[test]
fn bitmap_index_queries_match_a_table_scan() {
    checks::check_queries(&mut Rng::new(SEED));
}

#[test]
fn sorted_and_clustered_columns_compress_and_random_dense_ones_do_not() {
    checks::check_compression(&mut Rng::new(SEED));
}

#[test]
fn all_six_checks_in_order_on_one_generator_as_the_binary_runs_them() {
    let mut rng = Rng::new(SEED);
    checks::check_extendible(&mut rng);
    checks::check_linear(&mut rng);
    checks::check_growth(&mut rng);
    checks::check_wah(&mut rng);
    checks::check_queries(&mut rng);
    checks::check_compression(&mut rng);
}
