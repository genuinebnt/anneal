//! Every demo and check of the recipe, one test each, on the big stack the machines need. The two random checks share
//! one generator in the binary; here each gets a fresh one, and the last test replays the binary's exact sequence.

use cps_closure_conversion_lambda_lifting::checks::{self, Rng, SEED, on_check_stack};

#[test]
fn one_program_gives_thirty_at_every_stage() {
    let text = on_check_stack(checks::demo_pipeline);
    assert!(text.contains("  source    : (let a 3"), "{text}");
    assert!(
        text.contains("direct calls: no closure is ever allocated"),
        "{text}"
    );
}

#[test]
fn cps_without_uniquify_captures_a_variable() {
    let text = on_check_stack(checks::demo_hygiene);
    assert!(
        text.contains("source = 11, CPS without uniquify = 20, CPS after uniquify = 11"),
        "{text}"
    );
}

#[test]
fn the_trampoline_removes_tail_recursion_only() {
    let text = on_check_stack(checks::demo_tail_calls);
    assert_eq!(
        text.lines().count(),
        8,
        "a header, a column line and six rows:\n{text}"
    );
}

#[test]
fn a_computation_saved_as_text_resumes() {
    let text = on_check_stack(checks::demo_checkpoint);
    assert!(
        text.contains("resumed from text: 12! = 479001600"),
        "{text}"
    );
}

#[test]
fn free_variables_agree_with_the_oracle() {
    let text = on_check_stack(|| checks::check_free_vars(&mut Rng::new(3)));
    assert!(
        text.contains("free-variable analysis agrees with the oracle"),
        "{text}"
    );
}

#[test]
fn every_stage_gives_the_source_result_on_random_programs() {
    let text = on_check_stack(|| checks::random_programs(&mut Rng::new(5)));
    assert!(text.contains("== 1500 random closed programs"), "{text}");
}

#[test]
fn the_report_replays_the_seeded_run() {
    let text = on_check_stack(|| {
        let mut rng = Rng::new(SEED);
        checks::check_free_vars(&mut rng) + &checks::random_programs(&mut rng)
    });
    assert!(
        text.contains("on 29007 subterms (16824 of them open)"),
        "{text}"
    );
    assert!(
        text.contains("1500 random closed programs (1177 with letrec)"),
        "{text}"
    );
    assert!(
        text.contains("turned 3627 call sites into direct"),
        "{text}"
    );
}
