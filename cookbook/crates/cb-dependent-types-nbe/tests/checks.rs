//! Every self-check of the recipe, one test each, on the big stack the checks need. The binary draws the random terms
//! of both differential checks from one generator seeded with `SEED`; the last test replays that sequence and pins
//! its counts.

use dependent_types_nbe::checks::{self, Rng, SEED, on_check_stack};

#[test]
fn the_kernel_accepts_the_proofs_and_rejects_the_wrong_programs() {
    let text = on_check_stack(checks::test_programs);
    assert!(
        text.contains("-- 18 definitions accepted by the kernel"),
        "{text}"
    );
    assert!(
        text.contains("   plus_comm 2 1\n      = refl Nat 3\n      : Id Nat 3 3"),
        "{text}"
    );
    assert!(
        text.contains("-- 20 deliberately wrong programs rejected"),
        "{text}"
    );
    assert!(
        text.contains("typed hole: hole ?proof : Id Nat n n"),
        "{text}"
    );
}

#[test]
fn holes_are_solved_or_rejected_for_the_right_reason() {
    let text = on_check_stack(checks::test_holes_and_scope);
    assert!(text.starts_with("-- holes:"), "{text}");
}

#[test]
fn nbe_agrees_with_naive_substitution() {
    let text = on_check_stack(|| checks::test_nbe_vs_naive(&mut Rng::new(7)));
    assert!(text.contains("1000 random System T terms"), "{text}");
}

#[test]
fn conversion_is_symmetric_transitive_and_tests_eta() {
    let text = on_check_stack(|| checks::test_conversion(&mut Rng::new(11)));
    assert!(text.contains("600 chains a~b~c"), "{text}");
}

#[test]
fn the_report_replays_the_seeded_run() {
    let text = on_check_stack(|| {
        let mut r = Rng::new(SEED);
        checks::test_nbe_vs_naive(&mut r) + &checks::test_conversion(&mut r)
    });
    assert!(
        text.contains("66 rewrites differ from their base up to eta only"),
        "{text}"
    );
    assert!(
        text.contains("   73 coincidentally equal independent pairs"),
        "{text}"
    );
}
