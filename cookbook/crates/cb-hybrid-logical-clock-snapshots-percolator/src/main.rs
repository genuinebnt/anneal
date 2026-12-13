//! The demo: run every check in the order of the old single file and print what they return. A failed check panics,
//! so the binary exits with an error.

use hybrid_logical_clock_snapshots_percolator::checks::*;

fn main() {
    show(check_crash_sweep());
    show(check_write_skew());
    show(check_percolator());
    show(check_calvin());
}

/// Prints a check's lines as soon as it returns, so a later failure still shows the tables before it.
fn show(lines: Vec<String>) {
    for line in lines {
        println!("{line}");
    }
}
