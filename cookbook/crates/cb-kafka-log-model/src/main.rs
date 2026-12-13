//! The demo: runs every check in the order of the old single file. Each prints what it found, and a failed check
//! panics, so the binary exits with an error.

use kafka_log_model::checks::*;

fn main() {
    demo_partitioning();
    demo_idempotence();
    demo_rebalance();
    check_log_models();
    check_delivery_modes();
    println!("all Kafka model checks passed");
}
