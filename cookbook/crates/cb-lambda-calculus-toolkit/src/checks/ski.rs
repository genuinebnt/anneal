//! Bracket abstraction: sizes of the three variants, Church arithmetic through combinators, and the round trip
//! lambda -> combinators -> lambda.

use std::fmt::Write;

use crate::combinators::{
    BC, BC_ETA, Cb, NAIVE, ap, cb_size, decode_f_x, from_comb, nf_cb, show_cb, to_comb,
};
use crate::encodings::{church, lib};
use crate::named::{alpha_eq, show};
use crate::parser::pt;
use crate::random::{Rng, random_closed};
use crate::reduce::{Out, Strat, run};

/// Bracket abstraction: sizes, Church arithmetic through combinators, and the round trip on random terms.
pub fn combinators(r: &mut Rng) -> String {
    let mut out = String::new();
    let t = lib(r"\f x. f (f x)");
    for (name, o) in [("naive", NAIVE), ("B,C", BC), ("B,C,eta", BC_ETA)] {
        let c = to_comb(&t, o);
        writeln!(
            out,
            "two = {name:<8} size {:>2}: {}",
            cb_size(&c),
            show_cb(&c)
        )
        .unwrap();
    }
    assert_eq!(show_cb(&to_comb(&pt(r"\x. x"), NAIVE)), "I");
    assert_eq!(show_cb(&to_comb(&pt(r"\x y. x"), NAIVE)), "S (K K) I");
    assert_eq!(show_cb(&to_comb(&pt(r"\x y. x"), BC)), "B K I");
    // observational: translate Church arithmetic, apply to atoms f and x, count the f's
    for (name, o) in [("naive", NAIVE), ("B,C", BC), ("B,C,eta", BC_ETA)] {
        for (op, f) in [
            ("add", (|a, b| a + b) as fn(usize, usize) -> usize),
            ("mul", |a, b| a * b),
        ] {
            for (m, n) in [(0, 0), (1, 2), (2, 3), (3, 3), (4, 2)] {
                let src = format!("{op} ({}) ({})", show(&church(m)), show(&church(n)));
                let c = ap(
                    ap(to_comb(&lib(&src), o), Cb::At("f".into())),
                    Cb::At("x".into()),
                );
                let r = nf_cb(&c, 100_000).expect("combinator reduction terminates");
                assert_eq!(decode_f_x(&r), Some(f(m, n)), "{name} {src}");
            }
        }
    }
    let sizes: Vec<usize> = [NAIVE, BC, BC_ETA]
        .iter()
        .map(|o| cb_size(&to_comb(&lib("mul"), *o)))
        .collect();
    writeln!(
        out,
        "size of `mul` as combinators: naive {} / B,C {} / B,C,eta {}",
        sizes[0], sizes[1], sizes[2]
    )
    .unwrap();
    assert!(sizes[1] < sizes[0] && sizes[2] <= sizes[1]);
    // no-eta variants: lambda -> combinator -> lambda keeps the beta normal form
    let (mut checked, mut skipped) = (0, 0);
    for i in 0..1500 {
        let t = random_closed(r, 3 + i % 3);
        let Out::Done(want, _) = run(&t, Strat::Normal, 500, 4000) else {
            continue;
        };
        for o in [NAIVE, BC] {
            let back = from_comb(&to_comb(&t, o));
            match run(&back, Strat::Normal, 1500, 20_000) {
                Out::Done(got, _) => {
                    assert!(
                        alpha_eq(&got, &want),
                        "SKI round trip changed the normal form of {}: {} vs {}",
                        show(&t),
                        show(&got),
                        show(&want)
                    );
                    checked += 1;
                }
                Out::Fuel(_) => skipped += 1,
            }
        }
    }
    writeln!(out,
        "lambda -> SKI/BC -> lambda keeps the normal form on {checked} runs ({skipped} skipped for fuel)"
    ).unwrap();
    assert!(checked > 300);
    out
}
