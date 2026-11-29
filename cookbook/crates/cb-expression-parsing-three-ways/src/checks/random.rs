//! The generated checks: random expressions must parse to the same tree in all four methods, round-trip through both
//! printers and evaluate the same on both evaluators; mutated strings must never panic and must fail the same way.

use crate::ast::{full, source_of};
use crate::checks::generator::{Rng, gen_expr, mutate};
use crate::diag::render;
use crate::driver::{parse_one, parse_program, parse_tokens};
use crate::eval::{eval, eval_rpn};
use crate::lexer::lex;
use crate::parser::METHODS;
use crate::parser::shunting_yard::{rpn_string, shunt};

pub fn check_random(n: usize) -> (usize, usize) {
    let mut rng = Rng::new(0x5EED_CAFE_F00D_1234);
    let (mut ok_evals, mut err_evals) = (0, 0);
    for k in 0..n {
        let tree = gen_expr(&mut rng, 2 + (k % 5) as u32);
        let text = source_of(&tree, 0);
        // 1. every method reproduces the generated tree from minimal-paren source
        for (name, m) in METHODS {
            let got = parse_one(&text, m)
                .unwrap_or_else(|d| panic!("{name} failed on `{text}`: {}", d.message));
            assert_eq!(got, tree, "{name}: AST differs for `{text}`");
        }
        // 2. pretty-print (fully parenthesised) -> parse round trip, even though `full` is a different surface syntax
        let fp = full(&tree);
        for (name, m) in METHODS {
            let again = parse_one(&fp, m)
                .unwrap_or_else(|d| panic!("{name} failed on full `{fp}`: {}", d.message));
            assert_eq!(full(&again), fp, "{name}: round trip");
        }
        // 3. evaluation: tree walk == RPN machine (and both see the same first error)
        let (rpn, _) = shunt(&lex(&text).0, 0).expect("shunt");
        let (a, b) = (eval(&tree), eval_rpn(&rpn));
        assert_eq!(a, b, "eval mismatch for `{text}` rpn={}", rpn_string(&rpn));
        if a.is_ok() {
            ok_evals += 1
        } else {
            err_evals += 1
        }
    }
    (ok_evals, err_evals)
}

pub fn check_fuzz(n_src: usize) -> (usize, usize, usize) {
    let mut rng = Rng::new(0xFEED_BEEF_0BAD_5EED);
    let (mut total, mut accepted, mut rejected) = (0, 0, 0);
    for k in 0..n_src {
        let base = source_of(&gen_expr(&mut rng, 1 + (k % 4) as u32), 0);
        for _ in 0..4 {
            let m = mutate(&mut rng, &base);
            total += 1;
            let (toks, lex_diags) = lex(&m);
            let mut results = vec![];
            for (_, f) in METHODS {
                results.push(parse_tokens(&toks, f));
                // Program mode must also never panic and must report in-bounds, char-aligned spans.
                let (_, diags) = parse_program(&m, f);
                for d in &diags {
                    assert!(
                        d.span.start <= d.span.end && d.span.end <= m.len(),
                        "span out of range for `{m}`"
                    );
                    assert!(
                        m.is_char_boundary(d.span.start) && m.is_char_boundary(d.span.end),
                        "span splits a char in `{m}`"
                    );
                    let _ = render(&m, d);
                }
            }
            if lex_diags.is_empty() {
                // all four methods must agree: same AST, or same error span
                match &results[0] {
                    Ok(e) => {
                        accepted += 1;
                        for (r, (name, _)) in results.iter().zip(METHODS) {
                            assert_eq!(r.as_ref().ok(), Some(e), "{name} disagrees on `{m}`");
                        }
                    }
                    Err(d0) => {
                        rejected += 1;
                        for (r, (name, _)) in results.iter().zip(METHODS) {
                            let d = r
                                .as_ref()
                                .err()
                                .unwrap_or_else(|| panic!("{name} accepted `{m}`"));
                            assert_eq!(
                                d.span, d0.span,
                                "{name} error span differs on `{m}`: {} vs {}",
                                d.message, d0.message
                            );
                        }
                    }
                }
            } else {
                rejected += 1;
            }
        }
    }
    (total, accepted, rejected)
}
