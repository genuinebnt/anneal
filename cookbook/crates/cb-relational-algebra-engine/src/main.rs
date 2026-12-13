//! The demo: runs every check (the same ones `cargo test` runs), and each prints its part of the report, ending with
//! the naive and the optimized plan for one three-table query.
//!    Run: cargo run --release -p cb-relational-algebra-engine

use relational_algebra_engine::checks;

fn main() {
    checks::type_test();
    checks::set_vs_bag();
    checks::operator_test();
    checks::rewrite_test();
    checks::optimizer_demo();
    println!("ok");
}
