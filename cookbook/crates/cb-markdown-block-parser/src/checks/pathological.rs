//! No quadratic blowup: fourteen families of hostile input, each at 8k and 32k bytes. The step counter must grow
//! about as fast as the input.

use std::cell::Cell;

use crate::STEPS;
use crate::html::to_html;
use crate::parse::parse;
use crate::printer::to_markdown;

fn steps_for(src: &str) -> u64 {
    STEPS.with(|s| s.set(0));
    let doc = parse(src).0;
    let _ = (to_html(&doc), to_markdown(&doc));
    STEPS.with(Cell::get)
}
/// Returns the number of input families, the worst growth of steps per byte, and the family that showed it.
pub fn pathological_inputs() -> (usize, f64, &'static str) {
    type Gen = fn(usize) -> String;
    let cases: [(&'static str, Gen); 14] = [
        ("nested quotes on one line", |n| ">".repeat(n) + " a"),
        ("many lines in a deep quote", |n| {
            (">".repeat(60) + " a\n").repeat(n / 60 + 1)
        }),
        ("nested list markers", |n| "- ".repeat(n / 2) + "a"),
        ("nested emphasis", |n| {
            "*a **a ".repeat(n / 14) + "b" + &" a** a*".repeat(n / 14)
        }),
        ("long runs of *", |n| {
            "*".repeat(n / 2) + "a" + &"*".repeat(n / 2)
        }),
        ("openers with no closer", |n| {
            "a_ ".repeat(n / 3) + &"*a ".repeat(n / 3)
        }),
        ("closers with no opener", |n| "a** ".repeat(n / 4)),
        ("mixed delimiters", |n| "*a_ ".repeat(n / 4)),
        ("open brackets", |n| "[".repeat(n)),
        ("nested brackets", |n| {
            "[".repeat(n / 2) + &"]".repeat(n / 2)
        }),
        ("many links after many [", |n| {
            "[".repeat(n / 2) + &"[a](u)".repeat(n / 12)
        }),
        ("unclosed destinations", |n| "[a](".repeat(n / 4)),
        ("backtick runs of every length", |n| {
            (1..)
                .map(|k| "`".repeat(k) + "a")
                .scan(0, |t, s| {
                    *t += s.len();
                    (*t <= n).then_some(s)
                })
                .collect()
        }),
        ("many reference definitions", |n| "[a]: /u\n".repeat(n / 8)),
    ];
    let mut worst: (f64, &'static str) = (0.0, "");
    for (name, make) in cases {
        let (small, big) = (make(8_000), make(32_000));
        let (a, b) = (steps_for(&small), steps_for(&big));
        // growth of steps per input byte: about 1 when linear, about 4 when quadratic (the input is 4 times bigger)
        let growth = (b as f64 / big.len() as f64) / (a as f64 / small.len() as f64);
        assert!(
            growth < 1.6,
            "{name}: steps grew super-linearly: {a} for {} bytes, {b} for {} bytes",
            small.len(),
            big.len()
        );
        assert!(
            b < 200 * big.len() as u64,
            "{name}: {b} steps for {} bytes",
            big.len()
        );
        if growth > worst.0 {
            worst = (growth, name);
        }
    }
    (cases.len(), worst.0, worst.1)
}
