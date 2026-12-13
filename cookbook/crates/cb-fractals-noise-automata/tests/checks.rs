//! Every self-check of the recipe, one test each, and the whole demo once. The checks live in `src/checks/`, because
//! the demo binary runs them too. Each one seeds its own generator, so the order does not matter.

use fractals_noise_automata::checks;

#[test]
fn the_mandelbrot_shortcut_and_smooth_colouring_hold() {
    checks::test_mandelbrot();
}

#[test]
fn noise_is_bounded_deterministic_and_continuous() {
    checks::test_noise();
}

#[test]
fn l_systems_have_the_segment_counts_their_rules_promise() {
    let segs = checks::test_lsystems();
    let names: Vec<&str> = segs.iter().map(|s| s.0).collect();
    assert_eq!(names, ["koch", "dragon", "plant"]);
    assert_eq!(segs[0].1.len(), 768);
}

#[test]
fn life_and_elementary_automata_follow_their_rules() {
    checks::test_life_and_eca();
}

#[test]
fn gray_scott_stays_in_range_and_forms_a_pattern() {
    checks::check_gray_scott();
}

#[test]
fn marching_squares_contours_close() {
    checks::check_marching_squares();
}

#[test]
fn the_demo_runs_every_check_and_draws_the_mosaic() {
    fractals_noise_automata::run();
}
