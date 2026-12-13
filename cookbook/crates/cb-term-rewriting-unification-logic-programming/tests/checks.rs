//! Every section's checks, one test each, on the big stack the checks expect. The binary runs the five sections on
//! one generator in a row; here each section starts from its own seed, so the counts differ from the binary's but
//! every property is checked the same way.

use term_rewriting_unification_logic_programming::checks::{self, Rng};
use term_rewriting_unification_logic_programming::on_big_stack;

const SEED: u64 = 0x0826_C0DE_0000_0001;

#[test]
fn unifiers_agree_and_give_most_general_unifiers() {
    let out = on_big_stack(|| checks::unification(&mut Rng::new(SEED)));
    assert!(out.contains("X =? f(X)  ->  no unifier"), "{out}");
    assert!(out.contains("3 algorithms agree"), "{out}");
}

#[test]
fn completion_gives_the_ten_group_rules() {
    let out = on_big_stack(|| checks::rewriting(&mut Rng::new(SEED)));
    assert!(
        out.contains("completed the 3 group axioms into 10 rules"),
        "{out}"
    );
    assert!(
        out.contains("cannot orient mul(_0,_1) = mul(_1,_0)"),
        "{out}"
    );
}

#[test]
fn prolog_agrees_with_brute_force_oracles() {
    let out = on_big_stack(|| checks::prolog(&mut Rng::new(SEED)));
    assert!(
        out.contains("append(X,Y,[1,2]): X=[], Y=[1,2] | X=[1], Y=[2] | X=[1,2], Y=[]"),
        "{out}"
    );
    assert!(
        out.contains("500 random program/query pairs agree"),
        "{out}"
    );
}

#[test]
fn minikanren_runs_relations_in_every_direction() {
    let out = on_big_stack(|| checks::kanren(&mut Rng::new(SEED)));
    assert!(
        out.contains("[(1, 12), (2, 6), (3, 4), (4, 3), (6, 2), (12, 1)]"),
        "{out}"
    );
    assert!(out.contains("agrees with the Prolog engine"), "{out}");
}

#[test]
fn datalog_matches_floyd_warshall_and_terminates_on_cycles() {
    let out = on_big_stack(|| checks::datalog(&mut Rng::new(SEED)));
    assert!(
        out.contains("naive and semi-naive both equal Floyd-Warshall"),
        "{out}"
    );
    assert!(out.contains("Datalog derives 4 facts and stops"), "{out}");
}
