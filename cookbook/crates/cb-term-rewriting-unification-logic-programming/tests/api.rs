//! The public API: the checks run in the binary's order on one generator, and `on_big_stack` passes a failed check on.

use term_rewriting_unification_logic_programming::checks::{self, Rng};
use term_rewriting_unification_logic_programming::on_big_stack;

#[test]
fn all_sections_in_order_on_one_generator_like_the_binary() {
    let lines = on_big_stack(|| {
        let mut rng = Rng::new(0x0826_C0DE_0000_0001);
        [
            checks::unification(&mut rng),
            checks::rewriting(&mut rng),
            checks::prolog(&mut rng),
            checks::kanren(&mut rng),
            checks::datalog(&mut rng),
        ]
    });
    assert!(
        lines[0].contains("1500 random pairs (465 unifiable)"),
        "{}",
        lines[0]
    );
    assert!(lines[2].contains("(1176 answers compared"), "{}", lines[2]);
}

#[test]
fn another_seed_passes_too() {
    on_big_stack(|| checks::unification(&mut Rng::new(7)));
}

#[test]
#[should_panic(expected = "a failed check")]
fn a_panic_on_the_big_stack_reaches_the_caller() {
    on_big_stack(|| panic!("a failed check"));
}
