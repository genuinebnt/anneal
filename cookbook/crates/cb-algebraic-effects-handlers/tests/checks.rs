//! Every self-check of the recipe, one test each. The checks print their part of the report (cargo test hides it
//! unless a test fails) and panic when something is wrong. They run on a big stack, as the demo binary does, because
//! the free monad recurses on the host stack.

use algebraic_effects_handlers::{checks, on_check_stack};

/// The seed the demo binary starts from. The binary passes one RNG from check to check, so a test replays the
/// checks before its own to start from the same state and see the same cases.
const SEED: u64 = 0x0813_EFFE_C75A_11D5;

fn rng_before(stop: &str) -> checks::Rng {
    let mut rng = checks::Rng::new(SEED);
    if stop == "parser" {
        return rng;
    }
    checks::demo_resumable_parser(&mut rng);
    if stop == "agreement" {
        return rng;
    }
    checks::test_agreement(&mut rng);
    rng
}

#[test]
fn one_perform_has_many_meanings() {
    on_check_stack(checks::demo_effects);
}

#[test]
fn a_cooperative_scheduler_is_a_handler() {
    let trace = on_check_stack(checks::demo_scheduler);
    assert_eq!(trace.join(" "), "0 13 22 12 21 11");
}

#[test]
fn the_order_of_handlers_is_part_of_the_meaning() {
    on_check_stack(checks::demo_composition_order);
}

#[test]
fn one_shot_continuations_reject_a_second_resume() {
    on_check_stack(checks::demo_one_shot);
}

#[test]
fn a_suspended_machine_parses_input_in_chunks() {
    on_check_stack(|| checks::demo_resumable_parser(&mut rng_before("parser")));
}

#[test]
fn rust_futures_give_the_same_schedule() {
    on_check_stack(|| {
        let trace = checks::demo_scheduler();
        checks::demo_rust_async(&trace);
    });
}

#[test]
fn all_three_implementations_agree_on_random_programs() {
    on_check_stack(|| checks::test_agreement(&mut rng_before("agreement")));
}

#[test]
fn the_state_laws_hold_in_random_contexts() {
    on_check_stack(|| checks::test_state_laws(&mut rng_before("laws")));
}
