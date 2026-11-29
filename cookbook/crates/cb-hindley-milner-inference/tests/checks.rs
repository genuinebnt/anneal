//! Every self-check of the recipe, one test each. The fuzz draws all its random terms from one generator seeded with
//! `SEED`, exactly as the binary does, so the last test also pins the report's counts.

use hindley_milner_inference::checks::{self, Rng, SEED};

#[test]
fn every_accepted_program_has_its_principal_type() {
    let text = checks::principal_types();
    assert_eq!(text.lines().count(), 18, "{text}");
    assert!(
        text.contains(": forall a b. (a -> b) -> [a] -> [b]"),
        "{text}"
    );
}

#[test]
fn every_rejected_program_points_at_the_right_fragment() {
    let text = checks::rejections();
    assert_eq!(text.matches("error: ").count(), 10, "{text}");
    assert!(text.contains("unbound variable `foo`"), "{text}");
}

#[test]
fn typed_programs_run_to_their_values() {
    assert_eq!(checks::runs(), 5);
}

#[test]
fn the_fuzz_replays_the_seeded_run() {
    let text = checks::fuzz(&mut Rng::new(SEED));
    assert!(text.contains("(avg 241 chars)"), "{text}");
    assert!(
        text.contains("200 ground-typed programs (4463 unifications)"),
        "{text}"
    );
    assert!(text.contains("200/200 ill-typed terms"), "{text}");
    assert!(text.contains("requested type: 66/200"), "{text}");
}

#[test]
fn the_fuzz_holds_on_another_seed() {
    let text = checks::fuzz(&mut Rng::new(0xDEAD_BEEF_1234_5678));
    assert!(text.contains("200/200 ill-typed terms"), "{text}");
}
