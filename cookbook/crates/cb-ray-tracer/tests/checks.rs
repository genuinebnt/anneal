//! Every self-check of the capstone, one test each. The checks live in `src/checks.rs`, because the binary runs them
//! too before it renders the gallery.
//!
//! The BVH speed-up check counts every ray-primitive test in the process, so it must run alone: it takes the write
//! side of `ALONE`, and every other test takes the read side.

use std::sync::{RwLock, RwLockReadGuard};

use ray_tracer::{checks, gallery};

static ALONE: RwLock<()> = RwLock::new(());

fn shared() -> RwLockReadGuard<'static, ()> {
    ALONE.read().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn regressions_each_fail_without_their_fix() {
    let _g = shared();
    checks::regressions();
}

#[test]
fn the_bvh_image_is_pixel_identical_to_brute_force() {
    let _g = shared();
    checks::check_bvh_matches_brute_force();
}

#[test]
fn the_thread_count_does_not_change_a_pixel() {
    let _g = shared();
    checks::check_thread_count_independence();
}

#[test]
fn known_pixels_mirror_shadow_and_thin_lens() {
    let _g = shared();
    checks::check_known_pixels();
}

#[test]
fn the_white_furnace_conserves_energy() {
    let _g = shared();
    checks::check_white_furnace();
}

#[test]
fn the_path_tracer_converges() {
    let _g = shared();
    checks::check_convergence();
}

#[test]
fn the_bvh_tests_at_most_a_twentieth_of_the_primitives() {
    let _alone = ALONE.write().unwrap_or_else(|e| e.into_inner());
    checks::check_bvh_speedup();
}

#[test]
fn the_gallery_renders_and_writes_three_pngs() {
    let _g = shared();
    gallery::render_gallery();
}
