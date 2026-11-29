//! Sections 1 and 2, with no server: the jar against simulated hosts, the SameSite table, the session store on an
//! injectable clock, and signed cookie values.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::cookie::{Cookie, SameSite, parse_set_cookie};
use crate::crypto::ct_eq;
use crate::dates::{fmt_http_date, parse_http_date};
use crate::jar::{Ctx, Jar, samesite_allows};
use crate::sessions::{Sessions, Why, sign_value, verify_value};
use crate::transcript::title;

pub fn jar_rules_demo() {
    title("cookie jar rules (pure, simulated hosts)");
    let now = Arc::new(AtomicU64::new(1_700_000_000));
    let mut jar = Jar::new(now.clone());
    let sets = [
        ("api.example.com", "/v1/items", "a=1"),
        (
            "api.example.com",
            "/v1/items",
            "b=2; Domain=example.com; Path=/",
        ),
        ("api.example.com", "/v1/items", "c=3; Domain=other.com"),
        ("api.example.com", "/", "d=4; Path=/admin; HttpOnly"),
        ("api.example.com", "/", "e=5; Secure"),
        ("api.example.com", "/", "f=6; Max-Age=60; Path=/"),
        (
            "api.example.com",
            "/",
            "g=7; Expires=Sun, 06 Nov 1994 08:49:37 GMT",
        ),
        ("api.example.com", "/", "h=8; Domain=com"),
        ("api.example.com", "/", "i=9; SameSite=None"),
    ];
    for (host, path, sc) in sets {
        println!(
            "{host}{path:<10} Set-Cookie: {sc:<45} => {}",
            jar.store(host, path, false, sc).unwrap_or_else(|e| e)
        );
    }
    let secure = jar.store(
        "api.example.com",
        "/",
        true,
        "s=10; Secure; Path=/; SameSite=None",
    );
    println!("(https) Set-Cookie: s=10; Secure; SameSite=None => {secure:?}");
    let at = |host, path, https| jar.header(host, path, https, Ctx::SameSite);
    let rows = [
        ("api.example.com", "/v1/items", false, "a=1; b=2; f=6"),
        ("api.example.com", "/v1/items/9", false, "a=1; b=2; f=6"), // a: default-path /v1 matches
        ("api.example.com", "/v2", false, "b=2; f=6"),
        ("api.example.com", "/admin/users", false, "d=4; b=2; f=6"), // longer path first
        ("www.example.com", "/", false, "b=2"), // only the Domain cookie crosses hosts
        ("example.com", "/", false, "b=2"),
        ("evil.com", "/", false, ""),
        ("badexample.com", "/", false, ""), // suffix match needs a dot boundary
        ("api.example.com", "/administrator", false, "b=2; f=6"), // /admin must not match /administrator
        ("api.example.com", "/", true, "b=2; f=6; s=10"),
    ];
    for (host, path, https, want) in rows {
        let got = at(host, path, https).unwrap_or_default();
        println!(
            "  GET {:<34} Cookie: {got}",
            format!("{}://{host}{path}", if https { "https" } else { "http" })
        );
        assert_eq!(got, want, "{host}{path}");
    }
    now.fetch_add(61, Ordering::SeqCst);
    assert_eq!(
        jar.header("api.example.com", "/v2", false, Ctx::SameSite)
            .unwrap(),
        "b=2",
        "Max-Age=60 cookie expired after 61s"
    );
    jar.store(
        "api.example.com",
        "/",
        false,
        "b=; Domain=example.com; Path=/; Max-Age=0",
    )
    .unwrap();
    assert_eq!(
        jar.header("api.example.com", "/v2", false, Ctx::SameSite),
        None,
        "Max-Age=0 deletes"
    );

    // round trip
    let c = Cookie {
        domain: Some("example.com".into()),
        path: Some("/".into()),
        max_age: Some(3600),
        expires: Some(784111777),
        secure: true,
        http_only: true,
        same_site: Some(SameSite::Strict),
        ..Cookie::new("k", "v")
    };
    let s = c.serialize();
    println!("\nserialized: {s}");
    assert_eq!(
        s,
        "k=v; Domain=example.com; Path=/; Max-Age=3600; Expires=Sun, 06 Nov 1994 08:49:37 GMT; Secure; HttpOnly; SameSite=Strict"
    );
    assert_eq!(parse_set_cookie(&s).unwrap(), c);
    assert_eq!(
        fmt_http_date(parse_http_date("Sun, 06 Nov 1994 08:49:37 GMT").unwrap()),
        "Sun, 06 Nov 1994 08:49:37 GMT"
    );
    println!();

    title("SameSite: which cookies does the browser attach? (y = sent)");
    let cols = [
        Ctx::SameSite,
        Ctx::CrossSiteNavGet,
        Ctx::CrossSiteNavPost,
        Ctx::CrossSiteSubrequest,
    ];
    println!(
        "{:<14}{:>12}{:>12}{:>12}{:>12}",
        "cookie", "same-site", "xsite-GET", "xsite-POST", "xsite-fetch"
    );
    for (label, ss, expect) in [
        (
            "Strict",
            Some(SameSite::Strict),
            [true, false, false, false],
        ),
        ("Lax", Some(SameSite::Lax), [true, true, false, false]),
        ("(unset=Lax)", None, [true, true, false, false]),
        (
            "None;Secure",
            Some(SameSite::None),
            [true, true, true, true],
        ),
    ] {
        let cells: Vec<bool> = cols.iter().map(|c| samesite_allows(ss, *c)).collect();
        println!(
            "{label:<14}{:>12}{:>12}{:>12}{:>12}",
            yn(cells[0]),
            yn(cells[1]),
            yn(cells[2]),
            yn(cells[3])
        );
        assert_eq!(cells, expect);
    }
    println!(
        "=> Lax blocks the classic cross-site auto-submitted POST form; it does NOT stop a same-site attacker (XSS, sibling subdomain), so keep the token.\n"
    );
}

fn yn(b: bool) -> &'static str {
    if b { "y" } else { "-" }
}

pub fn session_and_signing_demo() {
    title("sessions (injectable clock) and signed cookies (pure)");
    let mut ss = Sessions {
        map: HashMap::new(),
        idle: 1800,
        absolute: 3600,
    };
    let a = ss.create(None, 0);
    assert_eq!(a.len(), 64, "256 random bits as hex");
    assert_ne!(a, ss.create(None, 0), "ids never repeat");
    let b = ss.rotate(Some(&a), "ann", 10);
    assert_ne!(a, b);
    assert_eq!(
        ss.get(&a, 10).err(),
        Some(Why::Missing),
        "fixation: the pre-login id is dead after rotation"
    );
    assert!(ss.get(&b, 1000).is_ok());
    assert!(
        ss.get(&b, 2800).is_ok(),
        "activity at 1000 resets the idle timer"
    );
    assert_eq!(ss.get(&b, 4700).err(), Some(Why::IdleExpired));
    let c = ss.rotate(None, "ann", 5000);
    for t in [5000 + 1500, 5000 + 3000] {
        assert!(ss.get(&c, t).is_ok());
    }
    assert_eq!(
        ss.get(&c, 5000 + 3700).err(),
        Some(Why::AbsoluteExpired),
        "kept alive by activity, still dies at the absolute limit"
    );
    println!(
        "idle (30 min) and absolute (60 min) timeouts enforced; rotation kills the pre-login id"
    );

    let key = b"demo-signing-key";
    let signed = sign_value(key, "theme:dark");
    println!("signed cookie value: {signed}");
    assert_eq!(verify_value(key, &signed), Some("theme:dark"));
    assert_eq!(
        verify_value(key, &signed.replace("dark", "lite")),
        None,
        "tampered value"
    );
    let mut flipped = signed.clone().into_bytes();
    let last = flipped.len() - 1;
    flipped[last] = if flipped[last] == b'A' { b'B' } else { b'A' };
    assert_eq!(
        verify_value(key, std::str::from_utf8(&flipped).unwrap()),
        None,
        "tampered signature"
    );
    assert_eq!(verify_value(b"other-key", &signed), None, "wrong key");
    assert_eq!(verify_value(key, "no-signature-at-all"), None);
    assert!(ct_eq(b"abc", b"abc") && !ct_eq(b"abc", b"abd") && !ct_eq(b"abc", b"ab"));
    println!();
}
