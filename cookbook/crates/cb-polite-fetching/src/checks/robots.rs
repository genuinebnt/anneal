//! robots.txt: a file with every trap at once, the groups that only might be ours, spellings that must compare equal,
//! and the answers to the request. Then the matcher against a plain, slow one on random input, and random hostile
//! files that must be read without a panic.

use crate::checks::random;
use crate::robots::{MAX_ROBOTS_BYTES, Robots, parse_robots, rule_matches};

pub fn robots_checks() {
    let file = b"\xEF\xBB\xBF# a comment\r\n\
User-agent: other\r\n\
Disallow: /\r\n\
\r\n\
User-Agent: *\r\n\
Disallow: /tmp/\r\n\
\r\n\
user-agent: DocBot/2.0   # our name, with a version\r\n\
User-agent: second\r\n\
\r\n\
Sitemap: http://good.test/map.xml\r\n\
Disallow: /shop/\r\n\
Allow: /shop/help\r\n\
Disallow: /*.pdf$\r\n\
Disallow: /same\r\n\
Allow: /same\r\n\
Disallow:\r\n\
\r\n\
User-agent: docbot\r\n\
Disallow: /later\r\n\
\r\n\
User-agent: third\r\n\
Disallow: /\r\n";
    let rules = parse_robots(file, "docbot");
    for (path, allowed) in [
        ("/", true),
        ("/tmp/x", true), // the * group does not apply to a crawler that is named
        ("/shop/", false),
        ("/shop/cart", false),
        ("/shop/help", true),
        ("/Shop/cart", true), // paths are case sensitive
        ("/a/b.pdf", false),
        ("/a/b.pdf?page=2", true), // `$` means the path and query end here
        ("/same/x", true),
        ("/later", false), // a second group for the same name is added to the first
        ("/robots.txt", true),
        ("/s%68op/cart", false), // %68 is `h`
    ] {
        assert_eq!(rules.allows(path), allowed, "{path}");
    }
    assert!(!parse_robots(file, "stranger").allows("/tmp/x"));
    assert!(parse_robots(file, "stranger").allows("/shop/cart"));
    // the longer pattern wins, whichever kind it is
    let nested = parse_robots(
        b"User-agent: *\nAllow: /docs/\nDisallow: /docs/private/\n",
        "docbot",
    );
    assert!(nested.allows("/docs/a") && !nested.allows("/docs/private/a"));
    // a byte order mark must not hide the first line
    assert!(!parse_robots(b"\xEF\xBB\xBFUser-agent: *\nDisallow: /x\n", "docbot").allows("/x"));
    assert!(parse_robots(b"User-agent: *\nDisallow: /\n", "docbot").allows("/robots.txt"));
    // a name that only might be ours: obey what it forbids, and never what it opens
    for name in ["docbot*", "docbot2.0", "DocBot.v2"] {
        let file = format!(
            "User-agent: *\nDisallow: /tmp\n\nUser-agent: {name}\nDisallow: /shop\nAllow: /tmp\n"
        );
        let robots = parse_robots(file.as_bytes(), "docbot");
        for (path, allowed) in [("/shop", false), ("/tmp", false), ("/other", true)] {
            assert_eq!(robots.allows(path), allowed, "{name} {path}");
        }
        let closed = format!("User-agent: *\nDisallow: /\n\nUser-agent: {name}\nAllow: /\n");
        assert!(
            !parse_robots(closed.as_bytes(), "docbot").allows("/x"),
            "{name}"
        );
    }
    assert!(parse_robots(b"User-agent: docbot-images\nDisallow: /\n", "docbot").allows("/x"));
    // a `$` before the end of a rule is an ordinary byte
    let dollar = parse_robots(b"User-agent: *\nDisallow: /a$b\n", "docbot");
    assert!(!dollar.allows("/a$b/c") && !dollar.allows("/a%24b") && dollar.allows("/ab"));
    // `bot` is not a group for `docbot`
    assert!(parse_robots(b"User-agent: bot\nDisallow: /\n", "docbot").allows("/x"));
    assert!(
        parse_robots(b"Disallow: /\n", "docbot").allows("/x"),
        "a rule before any group is ignored"
    );
    assert!(!parse_robots(b"User-agent: *\nDisallow: *\n", "docbot").allows("/x"));
    // spellings that must compare equal, and ones that must not
    let encoded = parse_robots(
        "User-agent: *\nDisallow: /café\nDisallow: /a%2fb\nDisallow: /star%2A\n".as_bytes(),
        "docbot",
    );
    for (path, allowed) in [
        ("/caf%c3%a9", false),
        ("/café", false),
        ("/a%2Fb", false),
        ("/a/b", true),
        ("/star*", false),
        ("/starx", true),
    ] {
        assert_eq!(encoded.allows(path), allowed, "{path}");
    }
    let mut big = b"User-agent: *\nAllow: /\n".to_vec();
    big.resize(MAX_ROBOTS_BYTES + 1, b'#');
    assert_eq!(parse_robots(&big, "docbot"), Robots::DisallowAll);
    let long = format!("User-agent: *\nDisallow: /{}\n", "a".repeat(5000));
    assert_eq!(parse_robots(long.as_bytes(), "docbot"), Robots::DisallowAll);
    assert!(!rules.allows(&format!("/{}", "a".repeat(5000))));

    let file = b"User-agent: *\nDisallow: /x\n".as_slice();
    assert!(!Robots::from_answer(Some((200, file)), "docbot").allows("/x"));
    assert_eq!(
        Robots::from_answer(Some((404, b"")), "docbot"),
        Robots::AllowAll
    );
    assert_eq!(
        Robots::from_answer(Some((410, b"")), "docbot"),
        Robots::AllowAll
    );
    for status in [301, 401, 403, 429, 500, 503] {
        assert_eq!(
            Robots::from_answer(Some((status, b"")), "docbot"),
            Robots::DisallowAll,
            "{status}"
        );
    }
    assert_eq!(Robots::from_answer(None, "docbot"), Robots::DisallowAll);
    println!("robots rules: ok");
}

/// The same matching, written the plain way: try every length for every `*`.
fn plain_match(pattern: &[u8], path: &[u8]) -> bool {
    match pattern {
        [] => true,
        [b'$'] => path.is_empty(),
        [b'*', rest @ ..] => (0..=path.len()).any(|skip| plain_match(rest, &path[skip..])),
        [c, rest @ ..] => path.first() == Some(c) && plain_match(rest, &path[1..]),
    }
}

pub fn random_robots_checks() {
    let mut seed = 7u64;
    let mut matched = 0;
    for _ in 0..200_000 {
        let pattern: Vec<u8> = (0..random(&mut seed, 8))
            .map(|_| b"ab/*$"[random(&mut seed, 5)])
            .collect();
        let path: Vec<u8> = (0..random(&mut seed, 9))
            .map(|_| b"ab/$"[random(&mut seed, 4)])
            .collect();
        let expected = plain_match(&pattern, &path);
        assert_eq!(
            rule_matches(&pattern, &path),
            expected,
            "{:?} {:?}",
            String::from_utf8_lossy(&pattern),
            String::from_utf8_lossy(&path)
        );
        matched += usize::from(expected);
    }
    assert!((20_000..180_000).contains(&matched));
    // hostile files: any bytes, cut anywhere, must be read without a panic
    let pieces: [&[u8]; 14] = [
        b"User-agent",
        b"Disallow",
        b"Allow",
        b":",
        b"*",
        b"$",
        b"\n",
        b"\r",
        b"#",
        b"/",
        b"%",
        b"%f",
        b"docbot",
        &[0xff, 0xC3, 0],
    ];
    for _ in 0..20_000 {
        let mut file = Vec::new();
        for _ in 0..random(&mut seed, 60) {
            file.extend_from_slice(pieces[random(&mut seed, pieces.len())]);
        }
        file.truncate(random(&mut seed, file.len() + 1));
        let robots = parse_robots(&file, "docbot");
        let _ = (
            robots.allows("/%"),
            robots.allows("/é%2"),
            robots.allows(""),
        );
    }
    println!("robots against a plain matcher, and hostile files: ok");
}
