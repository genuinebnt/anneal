//! The checks that need no network: the address text against a list of hostile spellings, sixty thousand random
//! texts read a second, naive way, and the public-address rule compared with a table of blocks on many addresses.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use reqwest::Url;

use crate::addresses::is_public;
use crate::checks::fakes::{origin, test_policy};
use crate::policy::{Origin, Refused, check_url};

pub fn address_text_checks() {
    let policy = test_policy(vec![
        origin("good.test", 80),
        Origin {
            scheme: "https",
            host: "good.test".into(),
            port: 443,
        },
    ]);
    for ok in [
        "http://good.test/",
        "http://good.test:80/a?b=1",
        "https://good.test/x",
        "http://GOOD.test/",
    ] {
        assert!(check_url(&policy, ok).is_ok(), "{ok} must pass");
    }
    let refused: &[(&str, Refused)] = &[
        ("http://good.test\\@evil.test/", Refused::Text),
        ("http://good.test/a b", Refused::Text),
        (" http://good.test/", Refused::Text),
        ("http://go\tod.test/", Refused::Text),
        ("http://go\nod.test/", Refused::Text),
        ("http://good。test/", Refused::Text),
        ("http:/good.test/", Refused::Text),
        ("http:good.test", Refused::Text),
        ("http:///good.test", Refused::Text),
        ("//good.test/", Refused::Text),
        ("file:///etc/hosts", Refused::Text),
        ("ftp://good.test/", Refused::Text),
        ("http://good.test:80:90/", Refused::Parse),
        ("http://good.test:65536/", Refused::Parse),
        ("http://", Refused::Parse),
        ("http://user@good.test/", Refused::UserInfo),
        ("http://:secret@good.test/", Refused::UserInfo),
        ("http://good.test@evil.test/", Refused::UserInfo),
        ("http://evil.test/", Refused::NotListed),
        ("http://good.test.evil.test/", Refused::NotListed),
        ("http://good.test%2eevil.test/", Refused::NotListed),
        ("http://evil.test#@good.test/", Refused::NotListed),
        ("http://good.test./", Refused::NotListed),
        ("http://good.test:8080/", Refused::NotListed),
        ("http://good.test:22/", Refused::NotListed),
        ("http://good.test:443/", Refused::NotListed),
        ("https://good.test:80/", Refused::NotListed),
        ("http://127.1/", Refused::NotListed),
        ("http://[::1]/", Refused::NotListed),
    ];
    for (text, why) in refused {
        assert_eq!(check_url(&policy, text).unwrap_err(), *why, "{text:?}");
    }
    assert_eq!(
        check_url(&policy, &format!("http://good.test/{}", "a".repeat(3000))).unwrap_err(),
        Refused::Text
    );
    // the parser rewrites these spellings, which is why a rule must look at the parsed host
    for spelling in [
        "http://127.1/",
        "http://0x7f000001/",
        "http://2130706433/",
        "http://0177.0.0.1/",
    ] {
        assert_eq!(
            Url::parse(spelling).unwrap().host_str(),
            Some("127.0.0.1"),
            "{spelling}"
        );
    }
    println!("address text: ok");
}

/// Hostile text must never panic, and whatever passes must have exactly the listed parts.
pub fn random_address_checks() {
    let policy = test_policy(vec![origin("good.test", 80)]);
    let pieces = [
        "http://",
        "https://",
        "good.test",
        "evil.test",
        "@",
        ":",
        "/",
        "//",
        "\\",
        "#",
        "?",
        ".",
        "%",
        "%2e",
        "%00",
        "[",
        "]",
        "::1",
        "127.0.0.1",
        "80",
        "8080",
        " ",
        "\t",
        "\0",
        "é",
        "。",
        "xn--",
        "..",
        "[::",
        "99999999999",
    ];
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut passed = 0;
    for _ in 0..60_000 {
        let mut text = String::from(if random(4) == 0 { "" } else { "http://" });
        if random(2) == 0 {
            text.push_str("good.test");
        }
        for _ in 0..random(7) {
            text.push_str(pieces[random(pieces.len())]);
        }
        if let Ok(url) = check_url(&policy, &text) {
            passed += 1;
            // a second, naive reading of the text: the host part ends at the first / ? or #
            let rest = text.strip_prefix("http://").expect("only http is listed");
            let authority = rest
                .split(['/', '?', '#'])
                .next()
                .unwrap()
                .to_ascii_lowercase();
            // an empty `@` or `:@` before the host carries no user name and passes
            let authority = authority.trim_start_matches([':', '@']).replace("%2e", ".");
            let (host, port) = authority.split_once(':').unwrap_or((&authority, ""));
            assert_eq!(host, "good.test", "{text:?}");
            assert!(
                port.is_empty() || port.trim_start_matches('0') == "80",
                "{text:?}"
            );
            assert_eq!(url.host_str(), Some("good.test"));
            assert_eq!(url.port_or_known_default(), Some(80));
        }
    }
    assert!(
        passed > 1000,
        "only {passed} random addresses passed, so the check above proves little"
    );
    println!("random addresses: ok ({passed} of 60000 passed)");
}

/// The same address rules written a second way, as a table of blocks, and compared on many addresses.
pub fn public_address_checks() {
    let refused = [
        "0.0.0.0",
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "100.127.255.255",
        "192.0.2.1",
        "198.18.0.1",
        "198.19.0.1",
        "198.51.100.1",
        "203.0.113.1",
        "224.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "::127.0.0.1",
        "fe80::1",
        "fc00::1",
        "fd00:ec2::254",
        "ff02::1",
        "64:ff9b::7f00:1",
        "64:ff9b:1::1",
        "2001::1",
        "2001:db8::1",
        "2002:7f00:1::",
        "3fff::1",
        "100::1",
        "5f00::1",
    ];
    for text in refused {
        assert!(!is_public(text.parse().unwrap()), "{text} must be refused");
    }
    for text in [
        "1.1.1.1",
        "100.63.255.255",
        "100.128.0.0",
        "172.15.0.1",
        "172.32.0.1",
        "2606:4700::1111",
        "::ffff:1.1.1.1",
    ] {
        assert!(is_public(text.parse().unwrap()), "{text} must pass");
    }
    // Not special in any registry, so the list lets it through. One cloud uses it for a platform service.
    assert!(is_public("168.63.129.16".parse().unwrap()));

    let v4: &[(&str, u32)] = &[
        ("0.0.0.0", 8),
        ("10.0.0.0", 8),
        ("100.64.0.0", 10),
        ("127.0.0.0", 8),
        ("169.254.0.0", 16),
        ("172.16.0.0", 12),
        ("192.0.0.0", 24),
        ("192.0.2.0", 24),
        ("192.31.196.0", 24),
        ("192.52.193.0", 24),
        ("192.88.99.0", 24),
        ("192.168.0.0", 16),
        ("192.175.48.0", 24),
        ("198.18.0.0", 15),
        ("198.51.100.0", 24),
        ("203.0.113.0", 24),
        ("224.0.0.0", 4),
        ("240.0.0.0", 4),
    ];
    let v6: &[(&str, u32)] = &[
        ("2001::", 23),
        ("2001:db8::", 32),
        ("2002::", 16),
        ("3fff::", 20),
    ];
    let in_v4 = |ip: u32, base: &str, bits: u32| {
        ip >> (32 - bits) == u32::from(base.parse::<Ipv4Addr>().unwrap()) >> (32 - bits)
    };
    let in_v6 = |ip: u128, base: &str, bits: u32| {
        ip >> (128 - bits) == u128::from(base.parse::<Ipv6Addr>().unwrap()) >> (128 - bits)
    };
    let mut seed = 42u64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for round in 0..200_000u32 {
        // half the time, land on or just beside a block's first or last address
        let (base, bits) = v4[random() as usize % v4.len()];
        let first = u32::from(base.parse::<Ipv4Addr>().unwrap());
        let last = first | (u32::MAX >> bits);
        let edge =
            [first, first.wrapping_sub(1), last, last.wrapping_add(1)][random() as usize % 4];
        let ip = if round % 2 == 0 {
            edge
        } else {
            random() as u32
        };
        let oracle = !v4.iter().any(|(base, bits)| in_v4(ip, base, *bits));
        assert_eq!(
            is_public(IpAddr::V4(ip.into())),
            oracle,
            "{}",
            Ipv4Addr::from(ip)
        );

        let (base, bits) = v6[random() as usize % v6.len()];
        let first = u128::from(base.parse::<Ipv6Addr>().unwrap());
        let last = first | (u128::MAX >> bits);
        let edge = [first, first - 1, last, last + 1][random() as usize % 4];
        let ip = if round % 2 == 0 {
            edge
        } else {
            (u128::from(random()) << 64 | u128::from(random())) >> (round % 4)
        };
        if Ipv6Addr::from(ip).to_ipv4_mapped().is_none() {
            let oracle =
                in_v6(ip, "2000::", 3) && !v6.iter().any(|(base, bits)| in_v6(ip, base, *bits));
            assert_eq!(
                is_public(IpAddr::V6(ip.into())),
                oracle,
                "{}",
                Ipv6Addr::from(ip)
            );
        }
    }
    println!("address ranges: ok");
}
