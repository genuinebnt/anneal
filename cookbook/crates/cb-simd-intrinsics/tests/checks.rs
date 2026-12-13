//! Every self-check of the old single file, one test each. The checks live in `src/checks.rs` and `src/bench.rs`,
//! because the binary runs them too and prints their counts and its table.

use simd_intrinsics::{bench, checks, variants};

#[test]
fn every_variant_equals_scalar_and_utf8_validation_equals_std() {
    checks::run_tests(&variants());
}

/// The benchmark asserts on every row that each variant returns the same result as the first. It runs on 16 MiB
/// inputs, so this test takes a few seconds in release.
#[test]
fn every_benchmark_row_agrees_across_variants() {
    bench::bench(&variants());
}
