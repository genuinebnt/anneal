//! The demo: every layer's check in order, each printing its line of the report.   Run: cargo run --release -p cb-serde-custom

use serde_custom::checks::{
    attributes_demo, borrowed_demo, custom_impls_demo, format_demo, fuzz_demo, seed_demo,
};

fn main() {
    custom_impls_demo();
    attributes_demo();
    borrowed_demo();
    seed_demo();
    format_demo();
    fuzz_demo();
    println!("all serde_custom checks passed");
}
