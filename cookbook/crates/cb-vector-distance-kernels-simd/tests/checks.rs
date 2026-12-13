//! Every self-check of the old single file, one test each. The checks live in `src/checks/`, because the binary runs
//! them too and prints their report lines. Each check seeds its own generator, so a test runs exactly what the binary
//! runs. The benchmark is not a test: it only prints timings.

use vector_distance_kernels_simd::checks;

#[test]
fn float_kernels_stay_within_the_proven_error_bound() {
    checks::test_float_kernels();
}

#[test]
fn hamming_kernels_match_a_bit_by_bit_oracle() {
    checks::test_hamming();
}

#[test]
fn f16_bf16_and_i8_storage_round_and_multiply_correctly() {
    checks::test_half_and_int8();
}

#[test]
fn the_norm_trick_loses_to_cancellation_on_near_duplicates() {
    checks::test_norm_trick_cancellation();
}

#[test]
fn batch_layouts_agree_and_early_abandon_never_overshoots() {
    checks::test_batch_and_early_abandon();
}

#[test]
fn summation_order_changes_the_answer_within_the_bound() {
    checks::test_summation();
}
