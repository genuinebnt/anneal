//! `anneal verify` on a two-problem content folder, through the real host runner: clippy runs as in Submit, and
//! rustfmt checks every Rust file. Needs cargo, clippy and rustfmt, like the rest of the workspace's checks.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;

const TRACK: &str = r#"code = "T9"
name = "Verify fixture"
section = "S"
tier = "core"
order = 99

[[stages]]
slug = "one"
name = "One"
band = "easy"
"#;

fn problem_toml(slug: &str, mode: &str) -> String {
    format!("slug = \"{slug}\"\ntitle = \"{slug}\"\nmode = \"{mode}\"\nlevel = \"easy\"\nstage = \"one\"\norder = 1\nstatus = \"ready\"\n")
}

/// `n` formatted tests of `add`, plus `extra` (another test) at the end.
fn tests(n: usize, extra: &str) -> String {
    let mut s = String::from("use solution::*;\n");
    for i in 0..n {
        write!(s, "\n#[test]\nfn adds_{i}() {{\n    check!(\"{i} + 1\", add({i}, 1), {});\n}}\n", i + 1).unwrap();
    }
    s.push_str(extra);
    s
}

fn write_problem(root: &Path, slug: &str, files: &[(&str, &str)]) {
    write_problem_in(root, slug, "write", files);
}

fn write_problem_in(root: &Path, slug: &str, mode: &str, files: &[(&str, &str)]) {
    let dir = root.join("tracks/t9-fixture/problems").join(slug);
    fs::create_dir_all(dir.join("tests")).unwrap();
    fs::create_dir_all(dir.join("wrong")).unwrap();
    fs::write(dir.join("problem.toml"), problem_toml(slug, mode)).unwrap();
    fs::write(dir.join("statement.md"), "Add two numbers.\n").unwrap();
    for (name, code) in files {
        fs::write(dir.join(name), code).unwrap();
    }
}

const STARTER: &str = "pub fn add(a: i32, b: i32) -> i32 {\n    let _ = (a, b);\n    todo!()\n}\n";
const SOLUTION: &str = "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n";

#[test]
fn verify_runs_clippy_like_submit_and_checks_rustfmt() {
    let tmp = tempfile::tempdir().unwrap();
    let content = tmp.path().join("content");
    fs::create_dir_all(content.join("tracks/t9-fixture")).unwrap();
    fs::write(content.join("tracks/t9-fixture/track.toml"), TRACK).unwrap();

    // Clean: clippy has nothing to say, every file is formatted, the wrong solution fails a test.
    let (visible, hidden) = (tests(5, ""), tests(8, ""));
    write_problem(
        &content,
        "clean",
        &[
            ("starter.rs", STARTER),
            ("solution.rs", SOLUTION),
            ("tests/visible.rs", &visible),
            ("tests/hidden.rs", &hidden),
            ("wrong/subtracts.rs", "pub fn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n"),
        ],
    );

    // Lints: the solution passes every test but trips a deny-by-default clippy lint, the wrong solution is caught by
    // clippy before a test sees it, and the starter isn't formatted.
    write_problem(
        &content,
        "lints",
        &[
            ("starter.rs", "pub fn add(a:i32,b:i32)->i32{let _=(a,b);todo!()}\n"),
            ("solution.rs", "pub fn add(a: i32, b: i32) -> i32 {\n    if a != a {\n        return 0;\n    }\n    a + b\n}\n"),
            ("tests/visible.rs", &visible),
            ("tests/hidden.rs", &hidden),
            ("wrong/subtracts.rs", "pub fn add(a: i32, b: i32) -> i32 {\n    if b != b {\n        return 0;\n    }\n    a - b\n}\n"),
        ],
    );

    // A hidden test trips a lint with any code: Submit fails for everyone, the reference solution included.
    let absurd = "\n#[test]\nfn never_below_zero() {\n    let v: u32 = 5;\n    let below = v < u32::MIN;\n    check!(\"5\", below, false);\n}\n";
    let hidden_lint = tests(8, absurd);
    write_problem(
        &content,
        "test-lint",
        &[
            ("starter.rs", STARTER),
            ("solution.rs", SOLUTION),
            ("tests/visible.rs", &visible),
            ("tests/hidden.rs", &hidden_lint),
            ("wrong/subtracts.rs", "pub fn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n"),
        ],
    );

    // Starter-only: a test clippy can settle from the starter's placeholder (`0 > 0` once `N` is inlined), so the
    // learner's first run would show a lint in a test file instead of a failing test. With the solution it is fine.
    let positive = "\n#[test]\nfn n_is_positive() {\n    check!(\"N\", N > 0, true);\n}\n";
    let visible_n = tests(5, positive);
    write_problem(
        &content,
        "starter-lint",
        &[
            ("starter.rs", &format!("{STARTER}\npub const N: usize = 0;\n")),
            ("solution.rs", &format!("{SOLUTION}\npub const N: usize = 3;\n")),
            ("tests/visible.rs", &visible_n),
            ("tests/hidden.rs", &hidden),
            ("wrong/subtracts.rs", "pub fn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n\npub const N: usize = 3;\n"),
        ],
    );

    // Fix-it whose bug is the lint (the reviewer's case): the starter's `for` always `break`s, so clippy's never_loop
    // fires on a loop whose `for` line the solution keeps. Removing the `break` is the exercise, not an author error.
    let first_even = |n: usize| {
        let mut s = String::from("use solution::*;\n");
        for i in 0..n as u32 {
            let v = format!("[{}, {}, {}]", 2 * i + 1, 2 * i + 2, 2 * i + 4);
            write!(s, "\n#[test]\nfn case_{i}() {{\n    check!(\"{v}\", first_even(&{v}), Some({}));\n}}\n", 2 * i + 2).unwrap();
        }
        s
    };
    let (visible_fe, hidden_fe) = (first_even(5), first_even(8));
    write_problem_in(
        &content,
        "first-even",
        "fix",
        &[
            ("starter.rs", "pub fn first_even(v: &[u32]) -> Option<u32> {\n    for &x in v {\n        if x % 2 == 0 {\n            return Some(x);\n        }\n        break;\n    }\n    None\n}\n"),
            ("solution.rs", "pub fn first_even(v: &[u32]) -> Option<u32> {\n    for &x in v {\n        if x % 2 == 0 {\n            return Some(x);\n        }\n    }\n    None\n}\n"),
            ("tests/visible.rs", &visible_fe),
            ("tests/hidden.rs", &hidden_fe),
            ("wrong/last.rs", "pub fn first_even(v: &[u32]) -> Option<u32> {\n    v.iter().rev().copied().find(|x| x % 2 == 0)\n}\n"),
        ],
    );

    let out = Command::new(env!("CARGO_BIN_EXE_anneal"))
        .args(["--content"])
        .arg(&content)
        .args(["verify", "t9", "--jobs", "2"])
        .env("ANNEAL_WORK_ROOT", tmp.path().join("work"))
        .output()
        .expect("anneal runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let report = format!("{stdout}\n{}", String::from_utf8_lossy(&out.stderr));
    assert!(!out.status.success(), "verify must fail:\n{report}");
    assert!(stdout.contains("ok    t9-clean"), "the clean problem passes with clippy on:\n{report}");
    assert!(stdout.contains("ok    t9-first-even"), "a fix-it whose bug is a lint is the learner's job:\n{report}");
    let section = |id: &str| {
        let rest = stdout.split(&format!("FAIL  t9-{id}\n")).nth(1).unwrap_or("");
        rest.lines().take_while(|l| l.starts_with(' ')).collect::<Vec<_>>().join("\n")
    };
    let expect = |id: &str, wants: &[&str]| {
        let got = section(id);
        for want in wants {
            assert!(got.contains(want), "t9-{id}: missing {want:?} in:\n{report}");
        }
        got
    };
    let lints = expect(
        "lints",
        &[
            "solution fails clippy, which Submit runs: clippy::eq_op at src/lib.rs:2",
            "wrong/subtracts.rs is rejected by clippy, not by a test: clippy::eq_op at src/lib.rs:2",
            "starter.rs isn't rustfmt-formatted",
        ],
    );
    assert!(!lints.contains("solution.rs isn't rustfmt-formatted"), "{report}");
    let test_lint = expect(
        "test-lint",
        &[
            "a test file fails clippy with the solution, so Submit fails for every learner: clippy::absurd_extreme_comparisons at tests/hidden.rs:",
            "wrong/subtracts.rs is rejected by clippy, not by a test: clippy::absurd_extreme_comparisons at tests/hidden.rs:",
        ],
    );
    assert!(!test_lint.contains("with the starter"), "reported once, as the solution's:\n{report}");
    let starter_lint = expect(
        "starter-lint",
        &["with the starter, a test file fails clippy before any test runs: clippy::absurd_extreme_comparisons at tests/visible.rs:"],
    );
    assert_eq!(starter_lint.lines().count(), 1, "only the starter's lint:\n{report}");
    assert!(stdout.contains("5 problems verified, 3 failed"), "{report}");
}
