//! The demo: runs every check (the same ones `cargo test` runs), and each prints its section of the report. Every
//! number is executed work, counted by the engine, so the report is the same on every machine.
//!    Run: cargo run --release -p cb-plan-cache-multiplan-trial

use plan_cache_multiplan_trial::checks;

fn main() {
    checks::section_fingerprints();
    checks::section_cache_correctness();
    checks::section_invalidation();
    checks::section_baselines();
    checks::section_trial();
    checks::section_udf();
    checks::section_hints();
    println!("\nall plan cache and multi-plan trial checks passed");
}
