//! The hand-written suites: programs with their principal types, programs that must be rejected (with the message
//! and the exact source fragment the error points at), and programs that must run to a known value.

use std::fmt::Write as _;

use crate::eval::run;
use crate::infer::{principal, render_error};
use crate::types::show_scheme;

const MAP: &str = "let rec map = \\f xs. uncons xs [] (\\h t. f h :: map f t) in map";
const FOLDR: &str = "let rec foldr = \\f z xs. uncons xs z (\\h t. f h (foldr f z t)) in foldr";
const LENGTH: &str = "let rec length = \\xs. uncons xs 0 (\\h t. 1 + length t) in length";

/// Every accepted program has exactly the principal type listed next to it. Returns the report's table.
pub fn principal_types() -> String {
    let (map, foldr, length) = (MAP, FOLDR, LENGTH);
    let accepted: Vec<(&str, &str)> = vec![
        ("\\x. x", "forall a. a -> a"),
        ("\\x y. x", "forall a b. a -> b -> a"),
        (
            "\\f g x. f (g x)",
            "forall a b c. (a -> b) -> (c -> a) -> c -> b",
        ),
        (
            "\\f x y. f y x",
            "forall a b c. (a -> b -> c) -> b -> a -> c",
        ),
        ("\\f x. f (f x)", "forall a. (a -> a) -> a -> a"),
        ("\\p. (snd p, fst p)", "forall a b. (a, b) -> (b, a)"),
        ("let id = \\x. x in (id 1, id true)", "(int, bool)"),
        (
            "let twice = \\f x. f (f x) in (twice (\\n. n + 1) 0, twice not true)",
            "(int, bool)",
        ),
        ("\\y. let f = \\x. y in f", "forall a b. a -> b -> a"),
        (
            "\\y. let f = \\x. y in (f 1, f true)",
            "forall a. a -> (a, a)",
        ),
        ("1 :: 2 :: []", "[int]"),
        ("[]", "forall a. [a]"),
        (map, "forall a b. (a -> b) -> [a] -> [b]"),
        (foldr, "forall a b. (a -> b -> b) -> b -> [a] -> b"),
        (length, "forall a. [a] -> int"),
        (
            "let rec fact = \\n. if n < 2 then 1 else n * fact (n - 1) in fact",
            "int -> int",
        ),
        ("let rec y = \\f. f (y f) in y", "forall a. (a -> a) -> a"),
    ];
    let mut out = String::new();
    writeln!(out, "principal types:").unwrap();
    for (s, want) in &accepted {
        let got = show_scheme(&principal(s).unwrap_or_else(|e| panic!("{s}: {}", e.msg)));
        writeln!(
            out,
            "  {:<44} : {got}",
            if s.len() > 44 {
                format!("{}...", &s[..41])
            } else {
                s.to_string()
            }
        )
        .unwrap();
        assert_eq!(&got, want, "principal type of {s}");
    }
    out
}

/// Rejections, with the exact source fragment each error points at. Returns the rendered errors.
pub fn rejections() -> String {
    let rejected: Vec<(&str, &str, &str)> = vec![
        ("\\x. x x", "infinite type", "x x"),
        ("\\f. (\\x. f (x x)) (\\x. f (x x))", "infinite type", "x x"), // the Y combinator
        (
            "(\\id. (id 1, id true)) (\\x. x)",
            "expected `int`, found `bool`",
            "true",
        ),
        ("1 + true", "expected `int`, found `bool`", "true"),
        (
            "if 1 then 2 else 3",
            "`if` condition: expected `bool`, found `int`",
            "1",
        ),
        ("if true then 1 else false", "`else` branch", "false"),
        ("foo 1", "unbound variable `foo`", "foo"),
        (
            "1 :: true :: []",
            "expected `[int]`, found `[bool]`",
            "true :: []",
        ),
        ("let rec k = 5 in k", "must be a function", "5"),
        ("fst 3", "expected `(a, b)`", "3"),
    ];
    let mut out = String::new();
    writeln!(out, "\nrejected (error, with source span):").unwrap();
    for (s, needle, frag) in &rejected {
        let e = principal(s).expect_err(s);
        assert!(
            e.msg.contains(needle),
            "{s}: message `{}` lacks `{needle}`",
            e.msg
        );
        assert_eq!(&s[e.lo..e.hi], *frag, "span of the error in {s}");
        writeln!(out, "{}\n", render_error(s, &e)).unwrap();
    }
    out
}

/// Programs run to the expected values (and the typed ones never get stuck). Prints nothing; returns how many ran.
pub fn runs() -> usize {
    let (map, foldr, length) = (MAP, FOLDR, LENGTH);
    let mut n = 0;
    for (s, want) in [
        (
            "let rec fact = \\n. if n < 2 then 1 else n * fact (n - 1) in fact 5",
            "120",
        ),
        ("let id = \\x. x in (id 1, id true)", "(1, true)"),
        (
            &format!("({map}) (\\x. x * 2) (1 :: 2 :: 3 :: [])"),
            "[2, 4, 6]",
        ),
        (
            &format!("({foldr}) (\\a b. a + b) 0 (1 :: 2 :: 3 :: 4 :: [])"),
            "10",
        ),
        (&format!("({length}) (true :: false :: [])"), "2"),
    ] {
        assert_eq!(run(s).unwrap().to_string(), want);
        n += 1;
    }
    n
}
