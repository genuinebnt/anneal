//! Every self-check of the recipe, one test each, on the big stack the checks need. The binary draws all random terms
//! from one generator seeded with `SEED`; here each check gets a fresh generator, so each test stands alone. The last
//! test replays the binary's exact sequence and pins its counts.

use lambda_calculus_toolkit::checks::{self, Rng, SEED, on_check_stack};

#[test]
fn substitution_avoids_capture_and_de_bruijn_matches() {
    let text = on_check_stack(checks::demo_substitution);
    assert!(text.contains(r"(\y. x)[x := y] = \y'. y"), "{text}");
}

#[test]
fn printing_and_parsing_round_trip_on_random_terms() {
    let text = on_check_stack(|| checks::parse_print(&mut Rng::new(SEED)));
    assert!(text.contains("500 random terms OK"), "{text}");
}

#[test]
fn alpha_equivalence_is_de_bruijn_equality() {
    let text = on_check_stack(|| checks::alpha_and_db(&mut Rng::new(3)));
    assert!(text.contains("1000 terms OK"), "{text}");
}

#[test]
fn the_strategy_table_shows_where_each_strategy_gives_up() {
    let text = on_check_stack(checks::demo_strategies);
    assert!(
        text.contains("add 2 2                    18           18        2        6"),
        "{text}"
    );
}

#[test]
fn named_and_de_bruijn_reducers_take_the_same_steps() {
    let text = on_check_stack(|| checks::named_vs_db(&mut Rng::new(5)));
    assert!(text.contains("4000 runs identical"), "{text}");
}

#[test]
fn every_reduction_order_reaches_the_same_normal_form() {
    let text = on_check_stack(|| checks::church_rosser(&mut Rng::new(7)));
    assert!(
        text.contains("pairwise normal-form comparisons agree"),
        "{text}"
    );
}

#[test]
fn both_machines_agree_with_the_reducer() {
    let text = on_check_stack(|| checks::machines(&mut Rng::new(11)));
    assert!(text.contains("by-need betas=14 forces=9"), "{text}");
}

#[test]
fn church_and_scott_encodings_compute_like_integers() {
    let text = on_check_stack(checks::encodings);
    assert!(text.contains("Scott numerals: O(1) predecessor"), "{text}");
}

#[test]
fn z_survives_call_by_value_where_y_diverges() {
    let text = on_check_stack(checks::cbv_and_fix);
    assert!(text.contains("value in 164 steps, decodes to 6"), "{text}");
}

#[test]
fn bracket_abstraction_keeps_the_meaning() {
    let text = on_check_stack(|| checks::combinators(&mut Rng::new(13)));
    assert!(text.contains("naive 109 / B,C 21 / B,C,eta 1"), "{text}");
}

#[test]
fn the_report_replays_the_seeded_run() {
    let text = on_check_stack(|| {
        let mut r = Rng::new(SEED);
        let mut out = String::new();
        for check in [
            checks::parse_print,
            checks::alpha_and_db,
            checks::named_vs_db,
            checks::church_rosser,
            checks::machines,
            checks::combinators,
        ] {
            out += &check(&mut r);
        }
        out
    });
    assert!(
        text.contains("4000 runs identical (3720 normal forms, 280 gave up)"),
        "{text}"
    );
    assert!(
        text.contains("3704 pairwise normal-form comparisons agree"),
        "{text}"
    );
    assert!(
        text.contains("agree with the reducer on 1414 terminating random terms"),
        "{text}"
    );
    assert!(
        text.contains("keeps the normal form on 2892 runs (0 skipped for fuel)"),
        "{text}"
    );
}
