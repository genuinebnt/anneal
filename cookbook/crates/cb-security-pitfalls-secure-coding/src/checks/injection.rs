//! The attacks on [`crate::injection`]: SQL, the shell and grep's arguments, HTML/JS/URL contexts, and log lines.

use std::process::Command;

use crate::injection::*;
use crate::rng::Rng;
use crate::tempdir::TempDir;
pub fn sql_injection() {
    let c = db();
    let bypass = "' OR '1'='1";
    assert_eq!(
        vuln_login(&c, "x", bypass).unwrap().len(),
        3,
        "attack: log in as everybody without a password"
    );
    let union = "x' UNION SELECT secret FROM users --";
    assert!(
        vuln_login(&c, union, "")
            .unwrap()
            .contains(&"bob-secret".to_string()),
        "attack: read another column"
    );
    assert!(
        fixed_login(&c, "x", bypass).unwrap().is_empty()
            && fixed_login(&c, union, "").unwrap().is_empty()
    );
    assert!(
        vuln_login(&c, "o'brien", "h3").is_err(),
        "the same bug also breaks honest users"
    );
    assert_eq!(fixed_login(&c, "o'brien", "h3").unwrap(), ["o'brien"]);
    assert_eq!(fixed_list(&c, "newest").unwrap()[0], "o'brien");
    assert!(fixed_list(&c, "name; DROP TABLE users").is_none());
}

pub fn command_injection() {
    for attack in [
        "x; echo INJECTED",
        "$(echo INJECTED)",
        "`echo INJECTED`",
        "x\necho INJECTED",
    ] {
        let out = vuln_greet(attack);
        assert!(
            out.contains("INJECTED") && !out.contains("echo INJECTED"),
            "attack ran: {attack:?} -> {out:?}"
        );
        assert_eq!(
            fixed_greet(attack),
            format!("hello {attack}\n"),
            "inert: printed back verbatim"
        );
    }
    assert_eq!(fixed_greet("world"), "hello world\n");
    let tmp = TempDir::new();
    let file = tmp.path().join("notes");
    std::fs::write(&file, "public line\ninternal: do not show\n").unwrap();
    // ARGUMENT injection needs no shell: "-e." is read by grep as the OPTION "pattern is ." which matches every line
    assert!(vuln_search("-e.", &file).contains("do not show"));
    assert_eq!(fixed_search("-e.", &file), "");
    assert_eq!(fixed_search("public", &file), "public line\n");
    // one "literal" argument can still hold several patterns: "zzz" or the empty one, which matches everything
    let two_patterns = "zzz\n";
    let raw = run(Command::new("grep")
        .args(["-F", "-e", two_patterns, "--"])
        .arg(&file));
    assert!(
        raw.contains("do not show"),
        "attack: -F -e -- is not enough"
    );
    assert_eq!(fixed_search(two_patterns, &file), "");
    assert_eq!(fixed_search("", &file), "");
}

pub fn xss() {
    let tag = "<img src=x onerror=alert(1)>";
    assert!(
        format!("<p>{tag}</p>").contains("<img"),
        "attack: unescaped text becomes markup"
    );
    assert!(!html_escape(tag).contains(['<', '>']));
    let breakout = "\" onmouseover=\"alert(1)";
    assert!(
        format!("<a title=\"{breakout}\">").contains("onmouseover=\"alert"),
        "attack: close the attribute"
    );
    assert!(!html_escape(breakout).contains('"'));
    // WRONG CONTEXT 1: correct HTML escaping in an UNQUOTED attribute does nothing against spaces
    assert!(format!("<a title={}>", html_escape("x onclick=alert(1)")).contains(" onclick="));
    // WRONG CONTEXT 2: HTML escaping does not neutralise a dangerous URL scheme
    assert_eq!(
        html_escape("javascript:alert(1)"),
        "javascript:alert(1)",
        "attack survives HTML escaping"
    );
    for bad in [
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        " javascript:alert(1)",
        "java\tscript:alert(1)",
        "data:text/html,x",
        "//evil.example",
        "/\\evil.example",
    ] {
        assert_eq!(safe_href(bad), None, "{bad:?}");
    }
    assert_eq!(
        safe_href("https://example.com/?a=1&b=2").unwrap(),
        "https://example.com/?a=1&amp;b=2"
    );
    // WRONG CONTEXT 3: a script block ends at "</script>" even inside a JS string
    let end_script = "</script><script>alert(1)//";
    assert!(
        format!("var s = '{}';", end_script.replace('\'', "\\'")).contains("</script>"),
        "attack: quote escaping is not enough"
    );
    assert!(!js_string(end_script).contains(['<', '>', '/', '\'', '"']));
    assert_eq!(js_string("a'😀"), "a\\u0027\\ud83d\\ude00");
    assert_eq!(
        url_component("a&admin=true#x"),
        "a%26admin%3Dtrue%23x",
        "a value cannot add parameters"
    );
    // property test: no escaper output ever contains a character that is special in its context
    let alphabet = [
        '<', '>', '"', '\'', '&', '\\', '\n', '/', 'a', ' ', 'é', '=', '#', '%', '\u{2028}',
    ];
    let mut r = Rng::new(5);
    for _ in 0..5000 {
        let s: String = (0..r.below(12))
            .map(|_| alphabet[r.below(alphabet.len() as u64) as usize])
            .collect();
        assert!(!html_escape(&s).contains(['<', '>', '"', '\'']));
        assert!(!js_string(&s).contains(['<', '>', '"', '\'', '/', '\n', '\u{2028}']));
        assert!(
            url_component(&s)
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-._~%".contains(c))
        );
    }
}

pub fn log_injection() {
    let forge = "bob\nINFO login succeeded user=admin";
    assert!(
        vuln_log(forge)
            .lines()
            .any(|l| l == "INFO login succeeded user=admin"),
        "attack: a forged line"
    );
    assert!(
        vuln_log("\x1b[2J").contains('\x1b'),
        "attack: terminal escape sequences"
    );
    let mut r = Rng::new(14);
    let alphabet = [
        '\n', '\r', '\x1b', '\0', '"', '\\', 'a', ' ', '\u{2028}', '\u{85}',
    ];
    for _ in 0..3000 {
        let s: String = (0..r.below(10))
            .map(|_| alphabet[r.below(alphabet.len() as u64) as usize])
            .collect();
        let line = fixed_log(&s);
        assert!(
            line.ends_with('\n')
                && line[..line.len() - 1]
                    .chars()
                    .all(|c| c.is_ascii() && !c.is_ascii_control()),
            "{line:?}"
        );
    }
}
