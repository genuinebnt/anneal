//! The demo: run every check in the order of the old single file and print what they return. A failed check panics,
//! so the binary exits with an error.

use buffer_management_vmcache_swizzling::checks::*;

fn main() {
    show(check_swizzling_correctness());
    show(check_swizzling_comparison());
    show(check_vmcache_interleavings());
    show(check_vmcache_stress());
}

/// Prints a check's lines as soon as it returns, so a later failure still shows the tables before it.
fn show(lines: Vec<String>) {
    for line in lines {
        println!("{line}");
    }
}
