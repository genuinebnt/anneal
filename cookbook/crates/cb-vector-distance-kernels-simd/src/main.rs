//! The binary: prints which kernels exist on this machine, runs every check in the order of the old single file, then
//! the benchmark. A failed check panics, so the binary exits with an error.

use vector_distance_kernels_simd::{bench, best_name, checks::*, variant_names};

fn main() {
    println!(
        "kernels on this machine: {:?}; dispatch picks '{}'",
        variant_names(),
        best_name()
    );
    test_float_kernels();
    test_hamming();
    test_half_and_int8();
    test_norm_trick_cancellation();
    test_batch_and_early_abandon();
    test_summation();
    bench();
    println!("\nall kernel checks passed");
}
