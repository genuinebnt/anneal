//! The self-checks of the old single file. The binary threads ONE generator through all of them, so the first test
//! runs that exact sequence (`checks::run`) and pins a few of the numbers it prints. The other tests run each part on
//! its own, from a fresh generator: they test that the claims hold beyond the binary's one run.

use dimensionality_reduction_jl_pca::{Rng, checks};

#[test]
fn the_binary_run_reproduces_its_printed_numbers() {
    let s = checks::run();
    assert_eq!(s.jl_k, 298);
    assert_eq!(s.lost_without_hd, 441);
    let r = &s.reduction;
    assert_eq!(format!("{:.3}", r.whitened_recall), "0.237");
    let pq: Vec<String> =
        r.pq.iter()
            .map(|(d, r10)| format!("{d:.3} {r10:.3}"))
            .collect();
    assert_eq!(
        pq,
        [
            "19.700 0.202",
            "19.607 0.220",
            "17.301 0.394",
            "2.875 0.724"
        ]
    );
    let (a, b) = r.scan_read_percent;
    assert_eq!(format!("{a:.1} {b:.1}"), "12.3 32.6");
}

#[test]
fn the_fast_hadamard_transform_equals_its_matrix() {
    checks::part_hadamard(&mut Rng::new(checks::SEED));
}

#[test]
fn jl_holds_at_the_bound_and_fails_well_below_it() {
    checks::part_jl(&mut Rng::new(checks::SEED));
}

#[test]
fn the_norm_ratio_variance_matches_its_formula() {
    checks::part_variance(&mut Rng::new(checks::SEED));
}

#[test]
fn pca_whitening_pq_rotations_and_prefixes_on_anisotropic_data() {
    checks::reduction_on_anisotropic_data(&mut Rng::new(checks::SEED));
}
