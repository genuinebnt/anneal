//! The demo: runs every check (the same ones `cargo test` runs) and prints what the demos show, then one big seeded
//! run with a report.   Run: cargo run --release -p cb-event-sourced-ledger

use std::io;

use event_sourced_ledger::{checks, demos};

fn main() -> io::Result<()> {
    checks::check_crc32();
    checks::check_commands();
    checks::check_reactor();
    checks::check_projection();
    checks::check_files();
    demos::demo_basics();
    demos::demo_upcasting();
    demos::demo_optimistic_concurrency();
    checks::seeded_runs();
    demos::demo_crash_recovery(7)?;
    println!("OK");
    Ok(())
}
