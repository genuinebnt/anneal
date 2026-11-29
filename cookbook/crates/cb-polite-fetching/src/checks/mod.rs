//! The checks, in the order the demo runs them. Only the last one touches a socket, on this machine; the others run
//! on a pretend clock. Each check panics on its first failed assert. `cargo test` runs them (`tests/checks.rs`), and
//! the binary runs them in order.

mod headers; // Retry-After against the RFC's dates and a plain calendar walk, and the User-Agent a server receives
mod pace; // pacing, backoff and stopping, one rule at a time
mod robots; // robots.txt rules, then the matcher against a plain one and hostile files
mod visits; // 2000 pretend visits, checked by what the pretend site saw

pub use headers::{retry_after_checks, user_agent_check};
pub use pace::pace_checks;
pub use robots::{random_robots_checks, robots_checks};
pub use visits::simulated_visits;

/// The xorshift every random check uses. It is seeded, so every run makes the same choices.
fn random(seed: &mut u64, n: usize) -> usize {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed % n as u64) as usize
}
