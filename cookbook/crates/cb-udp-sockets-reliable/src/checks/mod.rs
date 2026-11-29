//! The checks of the old report. `cargo test` runs each one as a test (`tests/checks.rs`), and [`run`] runs them all in
//! the report's order for the binary. Each returns the lines it reports and panics with a message that says what broke.
//!
//! Part 1 talks to real sockets on 127.0.0.1, so a few of its printed numbers depend on the OS (how SO_REUSEPORT
//! spreads datagrams, the default buffer sizes, how far the listen backlog is rounded up). It asserts only what holds
//! everywhere. Part 2 runs on a seeded simulation, so its table is the same on every run.

mod options; // Part 1: socket options through libc
mod reliable; // Part 2: the RTO estimator and the three protocols compared
mod sockets; // Part 1: TCP vs UDP boundaries, truncation, connect, broadcast and multicast

pub use options::demo_socket_options;
pub use reliable::{demo_reliable, test_rto_estimator};
pub use sockets::{
    demo_broadcast_multicast, demo_connect, demo_datagram_boundaries, demo_truncation, tcp_contrast,
};

/// Runs every check in the report's order and hands each line to `out` as soon as its check has passed.
pub fn run(out: &mut dyn FnMut(&str)) {
    let mut show = |lines: Vec<String>| lines.iter().for_each(|l| out(l));
    show(tcp_contrast());
    show(demo_datagram_boundaries());
    show(demo_truncation());
    show(demo_connect());
    show(demo_broadcast_multicast());
    show(demo_socket_options());
    show(demo_reliable());
}
