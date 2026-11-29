//! Every self-check of the recipe, one test each, and the whole demo once. The checks live in `src/checks/`, because
//! the demo binary runs them too. Each one seeds its own generator, so the order does not matter.

use lines_curves_fills::checks;

#[test]
fn bresenham_is_8_connected_and_hits_both_ends() {
    checks::test_bresenham();
}

#[test]
fn wu_coverage_sums_to_one() {
    checks::test_wu();
}

#[test]
fn midpoint_circles_and_ellipses_stay_within_a_pixel() {
    checks::test_circles();
}

#[test]
fn fills_agree_with_their_oracles() {
    checks::test_fills();
}

#[test]
fn curves_flatten_within_tolerance_and_catmull_rom_is_c1() {
    checks::test_curves();
}

#[test]
fn signed_distance_fields_hold_their_values() {
    checks::test_sdf();
}

#[test]
fn the_font_draws_every_glyph_bit_once() {
    checks::test_text();
}

#[test]
fn the_demo_runs_every_check_and_draws_the_composite() {
    lines_curves_fills::run();
}
