//! The public API, used the way a reader would: finding the real client address in an `X-Forwarded-For` chain.

use std::net::IpAddr;

use reverse_proxy_load_balancer::real_client_ip;

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

#[test]
fn the_client_is_the_first_untrusted_address_from_the_right() {
    let xff = "6.6.6.6, 198.51.100.7, 203.0.113.9, 10.0.0.2";
    assert_eq!(
        real_client_ip(xff, &[ip("10.0.0.2"), ip("203.0.113.9")]),
        Some(ip("198.51.100.7"))
    );
    assert_eq!(
        real_client_ip(xff, &[ip("10.0.0.2")]),
        Some(ip("203.0.113.9"))
    );
    assert_eq!(real_client_ip(xff, &[]), Some(ip("10.0.0.2")));
}

#[test]
fn garbage_entries_are_skipped_and_all_trusted_means_unknown() {
    assert_eq!(
        real_client_ip("not-an-ip, 192.0.2.1, unknown", &[]),
        Some(ip("192.0.2.1"))
    );
    assert_eq!(real_client_ip("10.0.0.1", &[ip("10.0.0.1")]), None);
    assert_eq!(real_client_ip("", &[]), None);
    assert_eq!(
        real_client_ip("::1, 2001:db8::1", &[ip("2001:db8::1")]),
        Some(ip("::1"))
    );
}
