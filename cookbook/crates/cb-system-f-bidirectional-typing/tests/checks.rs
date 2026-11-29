//! Every self-check of the recipe, one test each, on the big stack the checks need. The binary draws all random terms
//! from one generator seeded with `SEED`; here each check gets a fresh generator, so each test stands alone. The last
//! test replays the binary's exact sequence and pins its counts.

use system_f_bidirectional_typing::checks::{self, Rng, SEED, on_check_stack};

#[test]
fn accepted_and_rejected_programs_match_the_suites() {
    let text = on_check_stack(checks::demo_and_suites);
    assert!(
        text.contains("(12 accepted, 20 rejected with the expected message)"),
        "{text}"
    );
}

#[test]
fn printing_and_parsing_round_trip_on_random_terms() {
    let text = on_check_stack(|| checks::parse_roundtrip(&mut Rng::new(SEED)));
    assert!(text.contains("400 random types, terms, erased terms"));
}

#[test]
fn both_checkers_agree_on_subtyping() {
    let text = on_check_stack(|| checks::subtyping(&mut Rng::new(7)));
    assert!(
        text.contains("3000 reflexive, 3000 generated chains"),
        "{text}"
    );
}

#[test]
fn well_typed_terms_never_get_stuck_and_keep_their_type() {
    let text = on_check_stack(|| checks::preservation(&mut Rng::new(11)));
    assert!(
        text.contains("progress + preservation: 3000 generated terms"),
        "{text}"
    );
}

#[test]
fn erased_terms_check_at_their_core_type() {
    let text = on_check_stack(|| checks::differential(&mut Rng::new(13)));
    assert!(text.contains("1500 erased terms accepted"), "{text}");
}

#[test]
fn polymorphic_types_obey_their_free_theorems() {
    let text = on_check_stack(|| checks::free_theorems(&mut Rng::new(17)));
    assert!(
        text.contains("300 identities, 300 consts, 300 pickers, 300 Church numerals"),
        "{text}"
    );
}

#[test]
fn a_subtype_value_works_wherever_the_supertype_is_expected() {
    let text = on_check_stack(|| checks::liskov(&mut Rng::new(19)));
    assert!(
        text.contains("1500 (subtype value, supertype use) pairs"),
        "{text}"
    );
}

#[test]
fn the_report_replays_the_seeded_run() {
    let text = on_check_stack(|| {
        let mut r = Rng::new(SEED);
        let mut out = checks::parse_roundtrip(&mut r);
        for check in [
            checks::subtyping,
            checks::preservation,
            checks::differential,
            checks::free_theorems,
            checks::liskov,
        ] {
            out += &check(&mut r);
        }
        out
    });
    assert!(text.contains("mutual-subtype pairs: 439"), "{text}");
    assert!(
        text.contains("48772 reduction steps, type got strictly smaller (subsumption) 607 times"),
        "{text}"
    );
    assert!(text.contains("1774 field reads/calls"), "{text}");
}
