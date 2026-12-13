//! The checks. `run` (the binary) calls them in order and draws the mosaic from what they return; `cargo test` runs
//! each one as a test (`tests/checks.rs`). Each panics with a clear message when something is wrong.

mod automata; // Life, elementary automata and Gray-Scott
mod contours; // marching squares: every crossing used once, every contour closed
mod fractals; // the cardioid shortcut, smooth colouring, L-systems
mod noise; // bounds, determinism and continuity of the noise functions

pub(crate) use automata::test_gray_scott;
pub use automata::test_life_and_eca;
pub(crate) use contours::{contour_field, test_marching};
pub use fractals::{test_lsystems, test_mandelbrot};
pub use noise::test_noise;

/// The noise seed of the demo's terrain, Worley and contour panes.
pub(crate) const DEMO_SEED: u64 = 2024;

/// The Gray-Scott check on its own. `run` keeps the field it returns to paint a pane.
pub fn check_gray_scott() {
    test_gray_scott();
}

/// The marching squares check on the demo's noise field.
pub fn check_marching_squares() {
    test_marching(&crate::noise::Noise { seed: DEMO_SEED });
}
