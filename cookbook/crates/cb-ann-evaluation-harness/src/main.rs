//! The binary: runs every check in the order of the old single file, from one generator. The checks print the report
//! as they go, and a failed check panics, so the binary exits with an error.

fn main() {
    ann_evaluation_harness::checks::run();
}
