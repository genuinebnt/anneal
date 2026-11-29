//! Every self-check of the recipe, one test each. The binary runs them in this order on one generator seeded with
//! `SEED`; here each check that draws random numbers gets its own fresh generator, so each test stands alone. The last
//! test replays the binary's exact sequence and pins its counts.

use abstract_interpretation_intervals::checks::{self, Rng, SEED};

#[test]
fn the_galois_connection_and_the_reduced_product() {
    let text = checks::galois();
    assert!(text.contains("alpha({1,2,5}) = R(1, 5)"), "{text}");
    assert!(text.contains("Prod(R(2, 6), Par(1))"), "{text}");
}

#[test]
fn every_abstract_operation_is_locally_sound_in_every_domain() {
    assert_eq!(checks::local_soundness(&mut Rng::new(SEED)), 3000);
    assert_eq!(checks::local_soundness(&mut Rng::new(12345)), 3000);
}

#[test]
fn a_diverging_loop_stops_for_every_fuel_budget() {
    assert_eq!(checks::fuel_regression(), 20);
}

#[test]
fn widening_converges_fast_and_narrowing_wins_back_the_bound() {
    let text = checks::widening();
    assert!(
        text.contains(
            "no widening (join only): exit i = Some(R(100, 100)), fixpoint iterations 100"
        )
    );
    assert!(text.contains("widening to infinity    : exit i = Some(R(100, 2147483647))"));
    assert!(text.contains("widening + narrowing x2 : exit i = Some(R(100, 100))"));
}

#[test]
fn parity_proves_the_odd_divisor_and_intervals_prove_the_indices() {
    let rows = checks::domain_table();
    assert_eq!(rows.len(), 6);
    let row = |name: &str| {
        rows.iter()
            .find(|r| r.name.starts_with(name))
            .unwrap()
            .proven
    };
    // interval, sign, parity, interval x parity
    assert_eq!(row("100 / (2*k + 1)"), [(3, 4), (1, 4), (1, 4), (4, 4)]);
    assert_eq!(row("sum table[0..8)"), [(2, 3), (0, 3), (0, 3), (2, 3)]);
    assert_eq!(row("sum table[0..=8]"), [(1, 3), (0, 3), (0, 3), (1, 3)]);
}

#[test]
fn zones_keep_the_differences_intervals_lose() {
    let text = checks::zones();
    assert!(text.contains("interval y - x = R(-10, 10); zones know y - x <= 0 and x - y <= 0"));
    assert!(text.contains("(i == n), so i in [0,100]"));
}

#[test]
fn zone_closure_equals_brute_force() {
    let (sat, unsat) = checks::zones_closure(&mut Rng::new(SEED));
    assert_eq!(sat + unsat, 600);
    assert!(sat > 0 && unsat > 0);
}

#[test]
fn the_analyses_are_sound_on_random_programs() {
    let r = checks::random_programs(&mut Rng::new(0x5EED_0000_0000_0001));
    assert_eq!(r.programs, 2000);
    assert!(r.observed > 0 && r.errors > 0);
    assert!(
        r.proven[0] >= r.proven[1],
        "narrowing and thresholds cannot lose checks"
    );
    assert!(
        r.proven[4] >= r.proven[0],
        "the product is at least as precise as intervals"
    );
}

#[test]
fn the_report_replays_the_seeded_run() {
    let mut rng = Rng::new(SEED);
    assert_eq!(checks::local_soundness(&mut rng), 3000);
    assert_eq!(checks::zones_closure(&mut rng), (489, 111));
    let r = checks::random_programs(&mut rng);
    assert_eq!(
        (r.observed, r.errors, r.fuse_without_widening),
        (2170080, 97098, 321)
    );
    assert_eq!((r.checks, r.checks_by_kind), (36728, [27809, 3571, 5348]));
    assert_eq!(r.proven, [31905, 30318, 15446, 874, 31924]);
}
