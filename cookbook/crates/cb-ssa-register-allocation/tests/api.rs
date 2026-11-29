//! The public API: the demo text, and the checks with other seeds than the binary uses.

use ssa_register_allocation::checks::random_programs;
use ssa_register_allocation::demo::demo;

#[test]
fn the_demo_shows_every_stage() {
    let text = demo();
    for stage in [
        "--- IR before SSA",
        "--- SSA (",
        "--- optimised SSA",
        "liveness fixpoint",
        "--- machine code, K=6",
        "--- machine code, K=3",
    ] {
        assert!(text.contains(stage), "missing {stage:?} in\n{text}");
    }
    assert!(text.contains("phi("), "the SSA form has phis");
}

#[test]
fn other_seeds_pass_too() {
    for seed in [1, 2, 3] {
        let s = random_programs(20, seed);
        assert_eq!(s.programs, 20);
        assert!(s.blocks >= 20);
    }
}
