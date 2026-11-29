//! Every self-check of the old single file, one test each, plus one test that replays the binary's exact run.
//!
//! The binary threads ONE seeded generator through all the checks and demos, so each sees the stream the one before
//! it left. The per-check tests below each start a fresh generator instead: the same checks on other random inputs.
//! The last test replays the binary's order and pins the numbers it prints.

use sparse_kernels_spmv_csr::Rng;
use sparse_kernels_spmv_csr::checks;

#[test]
fn every_format_and_kernel_equals_the_dense_oracle() {
    checks::test_formats_against_dense(&mut Rng::new(884));
}

#[test]
fn merge_path_diagonals_are_monotone_and_match_the_row_ends() {
    checks::test_merge_path_partition(&mut Rng::new(884));
}

#[test]
fn level_scheduled_sptrsv_equals_the_serial_solve() {
    checks::test_sptrsv(&mut Rng::new(884));
}

#[test]
fn rcm_recovers_paths_and_shrinks_scrambled_bandwidth() {
    checks::test_rcm(&mut Rng::new(884));
}

#[test]
fn the_uniform_demo_kernels_agree() {
    checks::demo_uniform(&mut Rng::new(884));
}

#[test]
fn merge_path_balances_the_skewed_matrix_and_sell_avoids_ell_padding() {
    checks::demo_skewed(&mut Rng::new(884));
}

#[test]
fn the_binary_run_prints_these_numbers() {
    let mut rng = Rng::new(884);
    checks::test_formats_against_dense(&mut rng);
    checks::test_merge_path_partition(&mut rng);
    assert_eq!(
        checks::test_sptrsv(&mut rng),
        (31, 5081),
        "SpTRSV levels and widest level"
    );
    assert_eq!(
        checks::test_rcm(&mut rng),
        (400, 6597, 812),
        "bandwidth original, scrambled, after RCM"
    );
    assert_eq!(
        checks::demo_uniform(&mut rng),
        (1_999_948, 2_051_824),
        "uniform nnz and SELL stored"
    );
    assert_eq!(
        checks::demo_skewed(&mut rng),
        (87_498, 50_000, 499_984),
        "row split, merge path, SELL stored"
    );
}
