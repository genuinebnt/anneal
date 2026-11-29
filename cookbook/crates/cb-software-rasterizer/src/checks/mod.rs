//! The checks. `run` (the binary) calls them in the old order between the gallery images; `cargo test` runs each one
//! as a test (`tests/checks.rs`). Each panics with a clear message when something is wrong.

mod coverage; // the top-left fill rule, barycentric weights, Bresenham
mod pipeline; // textures, winding, the z-buffer, culling, clipping, perspective-correct texturing

pub use coverage::{test_barycentrics, test_bresenham, test_fill_rule};
pub use pipeline::{
    test_backface_culling, test_depth_culling_clipping, test_texture_warp, test_textures,
    test_winding,
};
