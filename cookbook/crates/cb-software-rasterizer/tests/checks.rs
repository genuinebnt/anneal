//! Every self-check of the recipe, one test each, and the whole demo once. The checks live in `src/checks/`, because
//! the demo binary runs them too. Each one seeds its own generator, so the order does not matter. Timings are printed,
//! never asserted.

use software_rasterizer::checks;

#[test]
fn the_top_left_rule_covers_every_pixel_exactly_once() {
    checks::test_fill_rule();
}

#[test]
fn barycentric_weights_sum_to_exactly_one() {
    checks::test_barycentrics();
}

#[test]
fn bresenham_hits_both_ends_with_8_connected_steps() {
    checks::test_bresenham();
}

#[test]
fn textures_wrap_and_filter() {
    checks::test_textures();
}

#[test]
fn meshes_wind_outward() {
    checks::test_winding();
}

#[test]
fn the_z_buffer_culling_and_clipping_behave() {
    checks::test_depth_culling_clipping();
}

#[test]
fn perspective_correct_texturing_differs_from_affine() {
    let (affine, perspective) = checks::test_texture_warp();
    assert_eq!(affine.len(), 200 * 150 * 3);
    assert_ne!(affine, perspective);
}

#[test]
fn back_face_culling_saves_work_but_no_pixel() {
    checks::test_backface_culling();
}

#[test]
fn the_demo_runs_every_check_and_renders_the_gallery() {
    software_rasterizer::run();
}
