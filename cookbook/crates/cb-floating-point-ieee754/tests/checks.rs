//! Every check of the recipe, one test each, in the order of the report. The checks live in `src/checks/`, because
//! the binary runs them too. The binary threads one seeded generator through the random checks; here each random check
//! starts its own from the same seed, so the cases differ but the properties are the same. The last test runs the
//! binary's exact sequence and pins the numbers it prints.

use floating_point_ieee754::checks::{self, Rng, SEED};

#[test]
fn hand_decoding_matches_the_hardware() {
    assert!(
        checks::check_layouts(&mut Rng::new(SEED))[0]
            .starts_with("layouts: hand decode/encode == hardware")
    );
}

#[test]
fn the_minifloat_is_right_for_every_pair_and_mode() {
    let lines = checks::exhaustive_minifloat();
    assert!(lines[0].starts_with("minifloat 1-4-3: 655360 soft add/mul results"));
    assert!(lines[1].ends_with("nearest-even 1 (stalls on ties), nearest-away 2"));
}

#[test]
fn binary16_is_right_on_random_pairs() {
    assert!(
        checks::random_binary16(&mut Rng::new(SEED))[0].starts_with("binary16: 30000 random pairs")
    );
}

#[test]
fn next_up_and_next_down_match_std() {
    let lines = checks::check_ulps(&mut Rng::new(SEED));
    assert!(lines[0].ends_with("ulps apart: 1"));
    assert!(lines.last().unwrap().starts_with("ulp/nextafter:"));
}

#[test]
fn the_stable_formulas_beat_the_naive_ones() {
    let lines = checks::cancellation();
    assert!(lines[0].ends_with("naive 0, stable 0.5"));
}

#[test]
fn kahans_determinant_beats_the_naive_one() {
    assert!(
        checks::fma_study(&mut Rng::new(SEED))[0]
            .starts_with("fma: Dekker two_prod == fma two_prod")
    );
}

#[test]
fn fsum_is_exact_and_the_compensated_sums_beat_naive() {
    let lines = checks::summation_study(&mut Rng::new(SEED));
    assert!(lines[0].ends_with("naive 0, kahan 0, neumaier 2, pairwise 0, exact 2"));
    assert_eq!(lines.len(), 8);
}

#[test]
fn comparison_pitfalls_behave_as_documented() {
    let lines = checks::comparison_pitfalls();
    assert_eq!(
        lines[0],
        "sorted with total_cmp: -inf -1.5 -0.0 0.0 2.0 inf NaN"
    );
}

#[test]
fn printing_is_shortest_and_round_trips() {
    assert!(checks::roundtrip(&mut Rng::new(SEED))[0].contains("print to the shortest string"));
}

#[test]
fn the_binary_run_prints_the_same_numbers() {
    let mut lines = Vec::new();
    checks::run(&mut |l| lines.push(l.to_string()));
    assert_eq!(lines.len(), 23);
    let has = |s: &str| lines.iter().any(|l| l.contains(s));
    assert!(has(
        "2x2 det abs error sum naive 2.667e-14 vs Kahan/fma 0.000e0"
    ));
    assert!(has("  naive     8.655e-17"));
    assert!(has("  kahan     1.967e-18"));
    assert!(has("  pairwise  6.991e-18"));
    assert!(has("round trip: 19989 random doubles"));
}
