//! The four demos of the report: one program through every stage, why uniquify comes first, tail calls and the
//! trampoline, and a defunctionalised computation saved to text and resumed.

use std::fmt::Write as _;

use crate::anf::anf;
use crate::checks::random::all_stages;
use crate::cps::{cps_program, run_cps};
use crate::defun::{Defun, Step, load, save};
use crate::eval::{Meter, count_calls, eval, eval_tr, int};
use crate::lang::show;
use crate::lift::lift_program;
use crate::names::{Fresh, unique};
use crate::parser::parse;

pub fn demo_pipeline() -> String {
    let mut out = String::new();
    writeln!(out, "== one program through every stage ==").unwrap();
    let src = parse("(let a 3 (letrec sum (n) (if (< n 1) 0 (+ (* a n) (sum (- n 1)))) (sum 4)))");
    assert_eq!(parse(&show(&src)), src, "printer and parser round trip");
    let fresh = Fresh::default();
    let u = unique(&src, &fresh);
    writeln!(out, "  source    : {}", show(&src)).unwrap();
    writeln!(out, "  uniquified: {}", show(&u)).unwrap();
    writeln!(out, "  ANF       : {}", show(&anf(&u, &fresh))).unwrap();
    writeln!(out, "  CPS       : {}", show(&cps_program(&u, &fresh))).unwrap();
    let (lifted, direct) = lift_program(&u);
    for (i, s) in lifted.supers.iter().enumerate() {
        writeln!(
            out,
            "  lifted    : @{i}({}) [{} extra] = {}",
            s.params.join(" "),
            s.extra,
            show(&s.body)
        )
        .unwrap();
    }
    writeln!(
        out,
        "  lifted    : main = {}   ({direct} direct calls: no closure is ever allocated)",
        show(&lifted.main)
    )
    .unwrap();
    let d = Defun::from_cps(&cps_program(&u, &fresh));
    for line in d.listing() {
        writeln!(out, "  defun     : {line}").unwrap();
    }
    let mut ignored = 0;
    assert_eq!(all_stages(&src, &mut ignored).0, 30);
    out
}

pub fn demo_hygiene() -> String {
    let mut out = String::new();
    writeln!(out, "== why uniquify comes first ==").unwrap();
    let src = parse("(let y 1 (+ y (let y 10 y)))");
    let right = int(&eval(&src, &None, &mut Meter::default()));
    let captured = run_cps(&cps_program(&src, &Fresh::default())).0;
    let fixed = run_cps(&cps_program(
        &unique(&src, &Fresh::default()),
        &Fresh::default(),
    ))
    .0;
    writeln!(
        out,
        "  {}: source = {right}, CPS without uniquify = {captured}, CPS after uniquify = {fixed}",
        show(&src)
    )
    .unwrap();
    assert_eq!(
        (right, captured, fixed),
        (11, 20, 11),
        "the inner `y` captures the outer one when code moves under it"
    );
    out
}

pub fn demo_tail_calls() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "== tail calls: evaluator recursion depth for sum(n) =="
    )
    .unwrap();
    let looping = |n: i64| {
        parse(&format!(
            "(letrec go (n acc) (if (< n 1) acc (go (- n 1) (+ acc n))) (go {n} 0))"
        ))
    };
    let nontail = |n: i64| {
        parse(&format!(
            "(letrec sum (n) (if (< n 1) 0 (+ n (sum (- n 1)))) (sum {n}))"
        ))
    };
    writeln!(
        out,
        "  {:<22} {:>8} {:>14} {:>14} {:>18}",
        "program", "n", "big-step depth", "trampoline", "CPS machine calls"
    )
    .unwrap();
    for n in [100i64, 1000, 10_000] {
        for (label, p) in [
            ("accumulator (tail)", looping(n)),
            ("n + sum (not tail)", nontail(n)),
        ] {
            let (mut plain, mut tramp) = (Meter::default(), Meter::default());
            let want = n * (n + 1) / 2;
            assert_eq!(int(&eval(&p, &None, &mut plain)), want);
            assert_eq!(int(&eval_tr(&p, &None, &mut tramp)), want);
            let (v, calls) = run_cps(&cps_program(
                &unique(&p, &Fresh::default()),
                &Fresh::default(),
            ));
            assert_eq!(v, want);
            writeln!(
                out,
                "  {label:<22} {n:>8} {:>14} {:>14} {calls:>18}",
                plain.max_depth, tramp.max_depth
            )
            .unwrap();
            assert!(
                plain.max_depth > n as usize,
                "the big-step interpreter always grows"
            );
            if label.starts_with("accumulator") {
                assert!(
                    tramp.max_depth <= 4,
                    "tail calls run in constant depth: {}",
                    tramp.max_depth
                );
            } else {
                assert!(
                    tramp.max_depth > n as usize,
                    "a trampoline cannot remove NON-tail recursion; CPS can (it moves it to the heap)"
                );
            }
        }
    }
    let mut calls = (0, 0);
    count_calls(&nontail(1), true, &mut calls);
    assert_eq!(
        calls,
        (1, 1),
        "(sum 1) is a tail call, (sum (- n 1)) under `+` is not"
    );
    out
}

pub fn demo_checkpoint() -> String {
    let mut out = String::new();
    writeln!(out, "== defunctionalised continuations are data ==").unwrap();
    let p = parse("(letrec fact (n) (if (< n 1) 1 (* n (fact (- n 1)))) (fact 12))");
    let d = Defun::from_cps(&cps_program(
        &unique(&p, &Fresh::default()),
        &Fresh::default(),
    ));
    // stop in the middle, keep ONLY the text, and resume
    let mut step = d.start();
    for _ in 0..7 {
        let Step::Apply(f, a) = step else {
            panic!("halted too early")
        };
        step = d.apply(&f, a);
    }
    let Step::Apply(f, a) = step else {
        panic!("halted too early")
    };
    let text = save(&f, &a);
    writeln!(out, "  state after 7 calls ({} bytes): {text}", text.len()).unwrap();
    drop((f, a));
    let (f, a) = load(&text).expect("loads");
    let mut step = d.apply(&f, a);
    let result = loop {
        match step {
            Step::Halt(v) => break v.int(),
            Step::Apply(f, a) => step = d.apply(&f, a),
        }
    };
    writeln!(out, "  resumed from text: 12! = {result}").unwrap();
    assert_eq!(result, 479_001_600);
    assert!(load("( 1 2").is_none(), "a truncated state is rejected");
    out
}
