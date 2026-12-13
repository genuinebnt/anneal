//! The checks. `run` (the binary) calls them in order before drawing the composite; `cargo test` runs each one as a
//! test (`tests/checks.rs`). Each panics with a clear message when something is wrong.

mod curves; // flatness tolerance, Catmull-Rom through its points and C1, the font
mod fills; // flood fill connectivity, polygon rules against an oracle, SDF values
mod lines; // Bresenham, Wu and midpoint circles against the true curves

pub use curves::{test_curves, test_text};
pub use fills::{test_fills, test_sdf};
pub use lines::{test_bresenham, test_circles, test_wu};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.f()
    }
}
