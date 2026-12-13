//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too before it prints its report.

use ssa_register_allocation::checks;

#[test]
fn the_sequentialiser_matches_parallel_copy_semantics() {
    let cycles = checks::test_sequentialiser();
    assert!(
        cycles > 0,
        "some of the 2000 random copy sets contain a cycle"
    );
}

#[test]
fn the_naive_lowerings_fail_and_the_correct_one_passes() {
    let p = checks::test_out_of_ssa_pitfalls();
    assert!(p.swap_cycles_broken >= 1 && p.swap_wrong > 0);
    assert!(p.lost_copy_edges_split >= 1 && p.lost_copy_wrong > 0);
    assert_eq!(p.lost_copy_inputs, 8);
}

#[test]
fn random_programs_agree_at_every_stage() {
    let s = checks::random_programs(300, 0x00C0_FFEE_1234_5678);
    assert_eq!(s.programs, 300);
    let t = &s.total;
    assert!(
        t.insts_after < t.insts_before,
        "the optimiser shrinks the code"
    );
    assert!(t.phis > 0 && t.ssa_defs > t.phis);
    for k in 0..4 {
        assert!(
            t.spills[k][0] <= t.spills[k][1],
            "on this seed, graph colouring spills no more than linear scan at K={}",
            k + 3
        );
    }
}
