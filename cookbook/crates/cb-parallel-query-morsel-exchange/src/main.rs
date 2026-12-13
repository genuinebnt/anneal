//! The demo: a tiny worked Q1, then every check (the same ones `cargo test` runs) and the measurements: speed-up
//! against Amdahl, skew, and parallel sorts.   Run: cargo run --release -p cb-parallel-query-morsel-exchange

use parallel_query_morsel_exchange::checks;

fn main() {
    checks::worked_example();

    checks::differential_queries();
    checks::exchange_tests();
    checks::stealing_tests();
    checks::scaling_tables();
    checks::skew_table();
    checks::sort_and_exchange_demo();
    println!("ok");
}
