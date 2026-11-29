//! The checks, one module per numbered section of the old report. `cargo test` runs each one as a test
//! (`tests/checks.rs`), and [`run`] runs them all in the report's order for the demo binary. Each check returns the
//! line(s) it reports and panics with a message that says what broke.

mod checksums; // 1. checksum vectors and the incremental update
mod dissect; // 2. build and dissect the scenario
mod fuzz; // 5. random and mutated packets and pcap files
mod pcap; // 4. pcap round trips and the capture summary
mod reassembly; // 3. fragments, the property test, the attacks

pub use checksums::{checksum_vectors, incremental_update};
pub use dissect::dissect_scenario;
pub use fuzz::fuzz;
pub use pcap::{capture_summary, pcap_round_trip};
pub use reassembly::{reassemble_scenario, reassembly_attacks, reassembly_property};

use crate::corpus::{Rng, scenario};

/// The seed of the one generator the whole report shares, in order: the incremental-update headers, the reassembly
/// property test and the fuzz all draw from it.
pub const SEED: u64 = 0x1234_5678_9abc_def1;

/// Runs every check in the report's order and hands each line to `out` as soon as its check has passed.
pub fn run(out: &mut dyn FnMut(&str)) {
    out(&checksum_vectors());
    let mut rng = Rng::new(SEED);
    out(&incremental_update(&mut rng));
    let (frames, whole) = scenario();
    out(&dissect_scenario(&frames));
    out(&reassemble_scenario(&whole));
    out(&reassembly_property(&mut rng));
    out(&reassembly_attacks());
    out(&pcap_round_trip(&frames));
    let (lines, capture) = capture_summary(&frames);
    lines.iter().for_each(|l| out(l));
    out(&fuzz(&mut rng, &frames, &capture));
}
