//! The public API, used the way a reader would use it: route a request, forward its deadline, register an
//! instance, hash a key to an instance, and spend a retry budget.

use api_gateway_service_discovery::{
    DEADLINE_HEADER, Headers, Registry, RetryBudget, Route, RouteError, Router, consistent_pick,
    forward_budget,
};

#[test]
fn the_deepest_matching_prefix_wins_and_its_methods_decide() {
    let mut r = Router::default();
    for (method, prefix, service) in [(None, "/", "home"), (Some("GET"), "/orders", "orders")] {
        r.add(Route {
            method,
            prefix,
            service,
        });
    }
    assert_eq!(r.find("GET", "/orders/9").unwrap().service, "orders");
    assert_eq!(
        r.find("GET", "/ordersx").unwrap().service,
        "home",
        "whole segments only"
    );
    assert_eq!(
        r.find("PUT", "/orders"),
        Err(RouteError::MethodNotAllowed),
        "no fall back to /"
    );
}

#[test]
fn each_hop_forwards_what_is_left() {
    let incoming = Headers::from([(DEADLINE_HEADER, "120".to_string())]);
    let out = forward_budget(&incoming, 1000, 30, 10).unwrap();
    assert_eq!(out[DEADLINE_HEADER], "80");
    assert!(
        forward_budget(&out, 1000, 80, 0).is_none(),
        "nothing left: do not call"
    );
}

#[test]
fn a_restarted_instance_gets_a_new_generation() {
    let mut reg = Registry::default();
    let first = reg.register(7, 0);
    let second = reg.register(7, 10);
    assert_ne!(first, second);
    assert!(
        !reg.heartbeat(7, first, 20),
        "the old process's heartbeat is ignored"
    );
    assert!(reg.heartbeat(7, second, 20));
    assert_eq!(reg.healthy(20), [7]);
}

#[test]
fn rendezvous_hashing_is_sticky() {
    let pick = consistent_pick(&[1, 2, 3], 42);
    assert_eq!(
        pick,
        consistent_pick(&[3, 1, 2], 42),
        "order of candidates does not matter"
    );
    assert_eq!(consistent_pick(&[], 42), None);
}

#[test]
fn a_ten_percent_budget_allows_one_retry_per_ten_requests() {
    let mut b = RetryBudget::new(10, 1);
    assert!(b.try_retry(), "the burst");
    assert!(!b.try_retry());
    (0..10).for_each(|_| b.on_request());
    assert!(b.try_retry() && !b.try_retry());
}
