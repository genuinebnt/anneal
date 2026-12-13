//! The binary: one seeded generator threaded through every check and demo, in the order of the old single file. A
//! failed check panics, so the binary exits with an error.

use sparse_kernels_spmv_csr::Rng;
use sparse_kernels_spmv_csr::checks::*;

fn main() {
    let mut rng = Rng::new(884);
    test_formats_against_dense(&mut rng);
    test_merge_path_partition(&mut rng);
    test_sptrsv(&mut rng);
    test_rcm(&mut rng);
    demo_uniform(&mut rng);
    demo_skewed(&mut rng);
    println!("\nall sparse-kernel checks passed");
}
