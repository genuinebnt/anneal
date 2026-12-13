//! The experiments of the old report, one module per group of sections. `cargo test` runs each one as a test
//! (`tests/checks.rs`), and [`run`] runs them all in the report's order for the binary. Each experiment seeds its own
//! simulation, returns the lines it reports, and panics with a message that says what broke.

use crate::{BASE_RTT, LINK_PPS};

mod algorithms; // 4. every algorithm through three networks, and their cwnd traces
mod basics; // 1. flow control, 2. slow start, 3. the NewReno sawtooth
mod fairness; // 5. fairness between competing flows, 6. Mathis' law

pub use algorithms::one_flow_each;
pub use basics::{flow_control, sawtooth, slow_start};
pub use fairness::{fairness, mathis};

/// Runs every experiment in the report's order and hands each line to `out` as soon as its experiment has passed.
pub fn run(out: &mut dyn FnMut(&str)) {
    let mut show = |lines: Vec<String>| lines.iter().for_each(|l| out(l));
    show(link_summary());
    show(flow_control());
    show(slow_start());
    show(sawtooth());
    show(one_flow_each());
    show(fairness());
    show(mathis());
}

/// The link every experiment uses: its rate, base RTT and bandwidth-delay product.
pub fn link_summary() -> Vec<String> {
    let mut out = Vec::new();

    let mbps = LINK_PPS * 1250.0 * 8.0 / 1e6;
    out.push(format!(
        "link {LINK_PPS} pkt/s ({mbps} Mbit/s at 1250 B), base RTT {:.0} ms, BDP ~ {:.0} packets",
        BASE_RTT / 1000.0,
        LINK_PPS * BASE_RTT / 1e6
    ));
    out
}
