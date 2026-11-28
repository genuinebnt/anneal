//! The demo: runs every check (the same ones `cargo test` runs), then renders the gallery.
//!   Run: cargo run --release -p cb-ray-tracer

use std::time::Instant;

use ray_tracer::{checks, gallery};

fn main() {
    let t_all = Instant::now();
    // 0. regressions: each line fails without its fix
    checks::regressions();
    checks::check_bvh_matches_brute_force();
    checks::check_thread_count_independence();
    checks::check_known_pixels();
    checks::check_white_furnace();
    checks::check_convergence();
    checks::check_bvh_speedup();
    gallery::render_gallery();
    println!("all checks passed in {:.2}s", t_all.elapsed().as_secs_f64());
}
