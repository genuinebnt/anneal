//! The demo: runs every check in the order of the old single file. Each prints what it found, and a failed check
//! panics, so the binary exits with an error.

use clock_sync_and_trace_context::checks::*;

fn main() {
    println!("== (a) clock synchronisation ==");
    demo_cristian_and_ntp();
    demo_berkeley();
    demo_step_vs_slew();
    println!("\n== (b) W3C Trace Context ==");
    demo_traceparent_validation();
    println!("\n== (c) spans, tree reconstruction, critical path ==");
    demo_critical_path_hand_built();
    demo_simulation();
    println!("\nall clock-sync and trace-context assertions passed");
}
