//! The public API, used the way a reader would: write a small program with the builders, then hunt its bugs three
//! ways and compare them with brute force.

use std::collections::BTreeSet;

use symbolic_execution_smt_lite::{
    Engine, Program, Res, Stmt, add, asg, assert_, brute_force_failures, dart, ge, iff, k, lt, ne,
    prog, run_concrete, sub, v,
};

/// `y = |x|`, then two claims: `y >= 0` (true) and `y != 4` (false for x = 4 and x = -4).
fn abs_with_a_bug() -> Program {
    prog(
        "abs",
        1,
        &[(-6, 6)],
        vec![
            iff(
                lt(v(0), k(0)),
                vec![asg(1, sub(k(0), v(0)))],
                vec![asg(1, v(0))],
            ),
            assert_(0, ge(v(1), k(0))),
            assert_(1, ne(v(1), k(4))),
        ],
    )
}

#[test]
fn symbolic_execution_finds_the_bug_brute_force_finds() {
    let p = abs_with_a_bug();
    assert_eq!(brute_force_failures(&p), BTreeSet::from([1]));
    for merge in [false, true] {
        let mut e = Engine::new(&p, merge, 8);
        e.run();
        assert_eq!(
            e.bugs().keys().copied().collect::<BTreeSet<_>>(),
            BTreeSet::from([1])
        );
        let input = &e.bugs()[&1];
        assert_eq!(
            run_concrete(&p, input),
            Res::Fail(1),
            "the counterexample replays"
        );
        assert_eq!(e.bound_hits(), 0);
    }
}

#[test]
fn concolic_testing_finds_it_too() {
    let p = abs_with_a_bug();
    let d = dart(&p, 8, vec![0]);
    let input = &d.bugs()[&1];
    assert_eq!(input[0].abs(), 4);
    assert!(d.runs() >= 2);
}

#[test]
fn a_loop_beyond_the_bound_is_reported_as_a_bound_hit() {
    // count up to x; with a bound of 3 the paths for x > 3 are cut off
    let p = prog(
        "count",
        1,
        &[(0, 6)],
        vec![Stmt::While(lt(v(1), v(0)), vec![asg(1, add(v(1), k(1)))])],
    );
    let mut e = Engine::new(&p, false, 3);
    e.run();
    assert!(e.bugs().is_empty());
    assert_eq!(e.bound_hits(), 1, "no bug found, but this is not a proof");
}
