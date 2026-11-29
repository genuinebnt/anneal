//! The two printed reports: the demo (one input through all four parsers) and the comparison table (code lines,
//! speed, recursion, how to extend, error quality).

use std::fmt::Write as _;
use std::time::Instant;

use crate::ast::{full, source_of};
use crate::checks::generator::{Rng, gen_expr};
use crate::driver::parse_one;
use crate::lexer::lex;
use crate::parser::shunting_yard::{rpn_string, shunt};
use crate::parser::{METHODS, m_pratt};
use crate::token::Token;

pub fn demo() -> String {
    let mut out = String::new();
    let _ = writeln!(out, "-- the same input through all four parsers --");
    for src in [
        "-2 ** 2 + f(a, b)[1].sq",
        "a ? b : c ? d : e",
        "a - b - c",
        "a ** b ** c",
    ] {
        let e = parse_one(src, m_pratt).expect("demo parses");
        let (rpn, _) = shunt(&lex(src).0, 0).expect("demo shunts");
        let _ = writeln!(
            out,
            "{src:<26} => {:<40} RPN: {}",
            full(&e),
            rpn_string(&rpn)
        );
        for (name, m) in METHODS {
            assert_eq!(parse_one(src, m).as_ref(), Ok(&e), "{name}");
        }
    }
    out
}

/// The four parser files. Each holds one method between its SECTION markers.
const PARSER_SOURCES: [&str; 4] = [
    include_str!("../parser/recursive_descent.rs"),
    include_str!("../parser/precedence_climbing.rs"),
    include_str!("../parser/pratt.rs"),
    include_str!("../parser/shunting_yard.rs"),
];

/// Code lines (not blank, not a comment) between `// SECTION-BEGIN <tag>` and `// SECTION-END <tag>`.
fn loc(tag: &str) -> usize {
    let me = PARSER_SOURCES.concat();
    let (begin, end) = (
        format!("// SECTION-BEGIN {tag}"),
        format!("// SECTION-END {tag}"),
    );
    let mut on = false;
    let mut n = 0;
    for l in me.lines() {
        if l.trim_start() == end {
            on = false;
        }
        if on && !l.trim().is_empty() && !l.trim_start().starts_with("//") {
            n += 1;
        }
        if l.trim_start() == begin {
            on = true;
        }
    }
    n
}

pub fn bench() -> String {
    let mut out = String::new();
    let mut rng = Rng::new(42);
    let sources: Vec<String> = (0..2000)
        .map(|k| source_of(&gen_expr(&mut rng, 2 + (k % 5) as u32), 0))
        .collect();
    let toks: Vec<Vec<Token>> = sources.iter().map(|s| lex(s).0).collect();
    let total_tokens: usize = toks.iter().map(Vec::len).sum();
    let _ = writeln!(
        out,
        "\n-- comparison ({} expressions, {total_tokens} tokens, 20 rounds each) --",
        sources.len()
    );
    let _ = writeln!(
        out,
        "{:<20} {:>5} {:>10} {:>13}  {:<34} error-message quality",
        "method", "LOC", "ns/token", "recursion", "extensibility"
    );
    let notes = [
        (
            "recursive descent",
            "recursive descent",
            "new operator = new function",
            "best: each rule knows what it expects",
        ),
        (
            "precedence climbing",
            "precedence climbing",
            "new operator = new table row",
            "good; expected sets are generic",
        ),
        (
            "pratt",
            "pratt",
            "rows + prefix/postfix/mixfix",
            "good; same hooks as recursive descent",
        ),
        (
            "shunting-yard",
            "shunting yard",
            "ops need stack-rule thought",
            "weakest: errors found via stack state",
        ),
    ];
    for ((name, m), (_, tag, ext, err)) in METHODS.iter().zip(notes) {
        let t0 = Instant::now();
        let mut sink = 0usize;
        for _ in 0..20 {
            for t in &toks {
                sink += m(t, 0).map(|(_, p)| p).unwrap_or(0);
            }
        }
        let ns = t0.elapsed().as_nanos() as f64 / (20 * total_tokens) as f64;
        let rec = if *name == "shunting-yard" {
            "none"
        } else {
            "depth-guarded"
        };
        let _ = writeln!(
            out,
            "{name:<20} {:>5} {ns:>10.1} {rec:>13}  {ext:<34} {err}",
            loc(tag)
        );
        assert!(sink > 0);
    }
    let _ = writeln!(
        out,
        "(LOC counts code lines between SECTION markers in the four parser files; timings are indicative, not a benchmark)"
    );
    out
}
