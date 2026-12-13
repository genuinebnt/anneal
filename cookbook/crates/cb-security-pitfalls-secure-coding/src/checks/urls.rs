//! The attacks on [`crate::urls`]: internal addresses spelled nine ways, DNS rebinding, and redirects that leave the site.

use std::cell::Cell;
use std::net::{IpAddr, Ipv4Addr};

use crate::urls::*;
pub fn ssrf() {
    let dns = |host: &str| -> Vec<IpAddr> {
        match host {
            "api.example.com" => vec!["93.184.215.14".parse().unwrap()],
            "api.example.com.evil.test" | "rebind.test" | "partner.example.com" => {
                vec!["10.0.0.7".parse().unwrap()]
            }
            "mixed.example.com" => vec![
                "93.184.215.14".parse().unwrap(),
                "127.0.0.1".parse().unwrap(),
            ],
            _ => vec![],
        }
    };
    let attacks = [
        "http://2130706433/",      // decimal 127.0.0.1
        "http://017700000001/",    // octal
        "http://0x7f.1/",          // hex, two parts
        "http://127.1/",           // short form
        "http://[::ffff:7f00:1]/", // IPv4-mapped IPv6 spelled in hex
        "http://[::1]/",
        "http://2852039166/latest/meta-data/", // 169.254.169.254, the cloud metadata address
        "http://api.example.com@10.0.0.7/",    // userinfo that LOOKS like the host
        "http://api.example.com.evil.test/",
    ];
    for a in &attacks {
        let reached = vuln_fetch_target(a, &dns).unwrap_or_else(|| panic!("blocklist stopped {a}"));
        assert!(
            !is_public(reached),
            "attack reaches an internal address: {a} -> {reached}"
        );
        assert_eq!(
            fixed_fetch_target(a, &["api.example.com"], &dns),
            None,
            "{a}"
        );
        let https = a.replacen("http://", "https://", 1);
        assert_eq!(
            fixed_fetch_target(&https, &["api.example.com"], &dns),
            None,
            "{https}"
        );
    }
    assert!(
        "2130706433".parse::<Ipv4Addr>().is_err() && "127.1".parse::<Ipv4Addr>().is_err(),
        "std is strict; other parsers are not: never validate with one parser and connect with another"
    );
    // an ALLOWED name that resolves inside (or partly inside) is still refused
    assert_eq!(
        fixed_fetch_target(
            "https://partner.example.com/",
            &["partner.example.com"],
            &dns
        ),
        None
    );
    assert_eq!(
        fixed_fetch_target("https://mixed.example.com/", &["mixed.example.com"], &dns),
        None
    );
    assert_eq!(
        fixed_fetch_target("https://api.example.com/v1?u=1", &["api.example.com"], &dns),
        Some("93.184.215.14".parse().unwrap())
    );
    // DNS REBINDING: the name answers "public" to the check and "internal" to the connect
    let answers = Cell::new(0);
    let rebinding = |_: &str| -> Vec<IpAddr> {
        answers.set(answers.get() + 1);
        vec![
            if answers.get() == 1 {
                "93.184.215.14"
            } else {
                "127.0.0.1"
            }
            .parse()
            .unwrap(),
        ]
    };
    let check_then_connect = |url: &str| {
        connect_target(url, &rebinding).filter(|&a| is_public(a))?; // the check
        connect_target(url, &rebinding) // resolves AGAIN
    };
    assert_eq!(
        check_then_connect("https://rebind.test/"),
        Some("127.0.0.1".parse().unwrap()),
        "attack: rebinding"
    );
    answers.set(0);
    let pinned = fixed_fetch_target("https://rebind.test/", &["rebind.test"], &rebinding).unwrap();
    assert!(
        is_public(pinned) && answers.get() == 1,
        "the caller must connect to THIS address (and re-check every redirect)"
    );
    for ip in ["8.8.8.8", "2606:4700:4700::1111"] {
        assert!(is_public(ip.parse().unwrap()));
    }
    for ip in [
        "0.0.0.0",
        "100.100.0.1",
        "192.168.1.1",
        "224.0.0.1",
        "fd00::1",
        "fe80::1",
        "::",
        "::ffff:8.8.8.8",
        "2002:7f00:1::",
    ] {
        assert!(!is_public(ip.parse().unwrap()), "{ip}");
    }
}

pub fn open_redirect() {
    for attack in [
        "//evil.example/x",
        "/\\evil.example",
        "/\t/evil.example",
        "/\n/evil.example",
    ] {
        assert!(
            vuln_redirect(attack).is_some_and(browser_leaves_site),
            "attack leaves the site: {attack:?}"
        );
        assert_eq!(fixed_redirect(attack), None);
    }
    for attack in ["https://evil.example", "javascript:alert(1)", ""] {
        assert_eq!(fixed_redirect(attack), None);
    }
    assert_eq!(fixed_redirect("/account?tab=2"), Some("/account?tab=2"));
    assert!(!browser_leaves_site("/account"));
}
