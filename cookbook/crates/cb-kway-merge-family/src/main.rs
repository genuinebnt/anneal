//! The binary: runs every part's checks, in the order of the old single file, printing a line per part. A failed check
//! panics, so the binary exits with an error.

fn main() {
    kway_merge_family::checks::run();
    println!("all kway_merge_family checks passed");
}
