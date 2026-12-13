//! The demo: runs every check in the order of the old single file. Each prints what it found, and a failed check
//! panics, so the binary exits with an error.

use metrics_prometheus_histograms_load_testing::checks::*;

fn main() {
    println!("== 1. quantiles: sketch vs fixed buckets ==");
    quantile_bounds_test();
    edge_case_test();
    println!("== 2. registry and exposition ==");
    registry_test();
    gauge_sampling_demo();
    println!("== 3. M/M/c and Little's law ==");
    queueing_test();
    println!("== 4. coordinated omission (2 s stall in a 100 s test) ==");
    coordinated_omission_test();
    println!("== 5. closed loop, open loop and the knee ==");
    load_curve_test();
    println!("all metrics and load-testing checks passed");
}
