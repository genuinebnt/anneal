//! The demo: runs every check (the same ones `cargo test` runs) and the four demos, and prints what each one found.
//!   Run: cargo run --release -p cb-egraph-equality-saturation

use egraph_equality_saturation::checks;

fn main() {
    print!("{}", checks::test_rules_sound());
    print!("{}", checks::test_congruence());
    print!("{}", checks::test_extraction_oracle());
    print!("{}", checks::test_dag_extraction());
    print!("{}", checks::test_order_independence());
    print!("{}", checks::demo_arithmetic());
    print!("{}", checks::demo_tensor_like());
    print!("{}", checks::demo_horner());
    print!("{}", checks::demo_explosion());
    print!("{}", checks::test_semantics());
    println!("all e-graph checks passed");
}
