//! The demo: run every check in the order of the old single file and print what they return. A failed check panics,
//! so the binary exits with an error.

use mvcc_version_storage_gc::checks::*;

fn main() {
    show(check_scripted());
    show(check_random_histories());
    show(check_perf_table());
    println!("all MVCC version storage / GC checks passed");
}

/// Prints a check's lines as soon as it returns, so a later failure still shows the tables before it.
fn show(lines: Vec<String>) {
    for line in lines {
        println!("{line}");
    }
}
