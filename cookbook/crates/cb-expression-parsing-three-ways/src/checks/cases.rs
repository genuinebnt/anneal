//! The hand-written checks: a precedence and associativity table, evaluation results, the exact span and message of
//! each error, and error recovery over a program with four bad statements.

use std::fmt::Write as _;

use crate::ast::full;
use crate::diag::{Diag, render};
use crate::driver::{parse_one, parse_program};
use crate::eval::{Val, eval};
use crate::parser::{METHODS, Method, m_pratt, m_rd};

fn ok_str(src: &str, m: Method) -> String {
    match parse_one(src, m) {
        Ok(e) => full(&e),
        Err(d) => format!("ERR@{}..{}", d.span.start, d.span.end),
    }
}

pub fn check_tables() {
    let table: &[(&str, &str)] = &[
        ("a - b - c", "((a - b) - c)"),
        ("a / b * c % d", "(((a / b) * c) % d)"),
        ("a ** b ** c", "(a ** (b ** c))"),
        ("a ? b : c ? d : e", "(a ? b : (c ? d : e))"),
        ("a ? b ? c : d : e", "(a ? (b ? c : d) : e)"),
        ("-2 ** 2", "(-(2 ** 2))"),
        ("(-2) ** 2", "((-2) ** 2)"),
        ("2 ** -2", "(2 ** (-2))"),
        ("2 ** -a ** 3", "(2 ** (-(a ** 3)))"),
        ("a + b * c - d", "((a + (b * c)) - d)"),
        ("a || b && c || d", "((a || (b && c)) || d)"),
        ("!a && b == c", "((!a) && (b == c))"),
        ("a || b ? c : d", "((a || b) ? c : d)"),
        ("a ? b : c || d", "(a ? b : (c || d))"),
        ("a < b == (c < d)", "ERR"),
        ("-a.b[1](2)", "(-a.b[1](2))"),
        ("f(a, b + 1)(c)[d].e", "f(a, (b + 1))(c)[d].e"),
        ("f()", "f()"),
        ("- - a", "(-(-a))"),
        ("a ? b + 1 : c * 2", "(a ? (b + 1) : (c * 2))"),
        ("x.y ** 2", "(x.y ** 2)"),
    ];
    for (src, want) in table {
        for (name, m) in METHODS {
            let got = ok_str(src, m);
            if *want == "ERR" {
                assert!(
                    got.starts_with("ERR"),
                    "{name}: `{src}` should be rejected, got {got}"
                );
            } else {
                assert_eq!(&got, want, "{name}: `{src}`");
            }
        }
    }
    // evaluation oracle values (a=3 b=-5 c=7 d=2 e=12)
    let evals: &[(&str, i64)] = &[
        ("-2 ** 2", -4),
        ("2 ** 3 ** 2", 512),
        ("10 - 4 - 3", 3),
        ("a ? b : c", -5),
        ("0 ? 1 : 0 ? 2 : 3", 3),
        ("max(a, b, c) + min(d, e)", 9),
        ("e.half ** 2 % 5", 1),
        ("5[0] + 5[1] + 5[2]", 2),
        ("2 ** -1 + 0", -1), // negative exponent -> error, see below; placeholder replaced by the explicit check
    ];
    for (src, want) in &evals[..evals.len() - 1] {
        let e = parse_one(src, m_pratt).expect("parses");
        assert_eq!(eval(&e), Ok(Val::Int(*want)), "{src}");
    }
    let e = parse_one("2 ** -1", m_pratt).expect("parses");
    assert_eq!(eval(&e), Err("negative exponent".into()));
    let e = parse_one("1 / (a - 3)", m_pratt).expect("parses");
    assert_eq!(eval(&e), Err("division by zero".into()));
}

/// Returns the rendered error of `1 + * 2`.
pub fn check_error_spans() -> String {
    // (source, expected error span as (start, end), message fragment)
    let cases: &[(&str, (usize, usize), &str)] = &[
        ("1 + * 2", (4, 5), "unexpected `*`"),
        ("a < b < c", (6, 7), "non-associative"),
        ("a == b != c", (7, 9), "non-associative"),
        ("(1 + 2", (6, 6), "end of input"),
        ("1 + ", (4, 4), "end of input"),
        ("a ? b", (5, 5), "end of input"),
        ("a ? b ) c", (6, 7), "unexpected `)`"),
        ("f(a,)", (4, 5), "unexpected `)`"),
        ("f(a b)", (4, 5), "identifier `b`"),
        ("a[1", (3, 3), "end of input"),
        ("a.", (2, 2), "end of input"),
        ("a.5", (2, 3), "number `5`"),
        ("1 2", (2, 3), "number `2`"),
        ("a : b", (2, 3), "unexpected `:`"),
        ("1 $ 2", (2, 3), "unexpected character `$`"),
        ("a = b", (2, 3), "did you mean `==`"),
        ("99999999999999999999", (0, 20), "too large"),
        ("1 + \u{e9}", (4, 6), "unexpected character"),
    ];
    for (src, (s, e), frag) in cases {
        for (name, m) in METHODS {
            let d = parse_one(src, m).expect_err(&format!("{name}: `{src}` must fail"));
            assert_eq!(
                (d.span.start, d.span.end),
                (*s, *e),
                "{name}: span for `{src}`"
            );
            assert!(
                d.message.contains(frag),
                "{name}: `{src}` message `{}` lacks `{frag}`",
                d.message
            );
        }
    }
    let d = parse_one("1 + * 2", m_pratt).unwrap_err();
    let shown = render("1 + * 2", &d);
    assert_eq!(
        shown,
        "error: unexpected `*`\n --> 1:5\n  |\n1 | 1 + * 2\n  |     ^ expected number, identifier, `(`, `-`, `!`"
    );
    shown
}

/// Returns the report: every diagnostic of the program, rendered, and the statements that survived.
pub fn check_recovery() -> String {
    let src = "1 + 2;\n(3 * ;\n4 $ 5;\nf(1, 2;\na < b < c;\n6 ** 7";
    let mut out = String::new();
    let _ = writeln!(
        out,
        "-- error recovery: one run, many diagnostics (recursive descent) --"
    );
    let (good, diags) = parse_program(src, m_rd);
    for d in &diags {
        let _ = writeln!(out, "{}", render(src, d));
    }
    let shown: Vec<String> = good.iter().map(full).collect();
    let _ = writeln!(out, "recovered statements: {shown:?}");
    assert_eq!(shown, ["(1 + 2)", "(6 ** 7)"]);
    assert_eq!(
        diags.len(),
        4,
        "one per bad statement: (3 * ; / lexer `$` / f(1, 2; / chained <"
    );
    assert!(diags[1].message.contains("unexpected character `$`"));
    for (name, m) in METHODS {
        let (g2, d2) = parse_program(src, m);
        assert_eq!(g2, good, "{name}: recovered statements");
        let spans = |ds: &[Diag]| ds.iter().map(|d| d.span).collect::<Vec<_>>();
        assert_eq!(spans(&d2), spans(&diags), "{name}: diagnostic spans");
    }
    out
}
