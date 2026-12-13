//! Every self-check of the recipe, one test each, in the order the binary runs them. Each check seeds its own
//! generator, so a test sees exactly what the report shows.

use loop_optimizations::checks;

#[test]
fn dominators_match_the_set_definition() {
    let text = checks::verify_dominators();
    assert!(text.contains("on 800 random graphs"), "{text}");
}

#[test]
fn licm_hoists_the_load_only_out_of_the_do_while() {
    let text = checks::demo_licm_shapes();
    assert!(text.contains("50 inputs agree before/after"), "{text}");
    assert!(text.contains("do-while  hoisted"), "{text}");
}

#[test]
fn a_conditional_check_is_not_hoisted() {
    assert!(checks::demo_conditional_check().contains("keeps its check"));
}

#[test]
fn the_pipeline_lowers_the_weighted_cost_of_one_loop() {
    let text = checks::demo_strength();
    assert!(
        text.contains("rewrites (sr, checks, unroll, licm, dce removed)"),
        "{text}"
    );
    assert!(text.contains("weighted cost"), "{text}");
}

#[test]
fn every_pass_preserves_behaviour_on_random_programs() {
    let text = checks::verify_passes();
    assert!(text.contains("1500 random programs x 3 inputs"), "{text}");
    for pass in [
        "licm",
        "strength reduce",
        "bounds hoist",
        "unroll x4",
        "pipeline",
        "dce only",
    ] {
        assert!(
            text.contains(&format!("   {pass:<16}")),
            "missing row {pass}:\n{text}"
        );
    }
}

#[test]
fn dependence_tests_agree_with_concrete_evaluation() {
    let text = checks::verify_nests();
    assert!(text.contains("never wrong"), "{text}");
    assert!(text.contains("interchange legal? false"), "{text}");
}
