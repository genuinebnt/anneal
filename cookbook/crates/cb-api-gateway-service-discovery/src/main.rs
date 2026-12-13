//! The demo: runs every check in the order of the old single file. Each prints what it found, and a failed check
//! panics, so the binary exits with an error.

use api_gateway_service_discovery::checks::*;

fn main() {
    println!("== 1. routing ==");
    routing_test();
    println!("== 2. deadline propagation ==");
    deadline_test();
    println!("== 3. service registry ==");
    registry_test();
    println!("== 4. load balancing ==");
    balancing_test();
    println!("== 5. breaker, retry budget, hedging ==");
    breaker_exact();
    retry_budget_test();
    hedging_test();
    println!(
        "== 6. gateway under failure injection (virtual 10 s, instance(s) sick from 2 s to 4 s) =="
    );
    gateway_test();
    println!("all gateway checks passed");
}
