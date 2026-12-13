//! Warnings on integer ranges and guards, and an or-pattern whose guard fails on the first alternative.

use std::fmt::Write;

use crate::compile::{Heuristic, compile_tree};
use crate::matrix::Matrix;
use crate::naive::naive_match;
use crate::tree::run;
use crate::types::{Arm, BYTE, Guard, OPT, PAIR, Pat, Value};
use crate::usefulness::{missing_case, redundant_arms, show_pat};

/// Missing ranges and unreachable arms on a byte, a guarded catch-all, and a guard on an or-pattern.
pub fn diagnostics_demo() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "-- diagnostics on integer ranges (domain 0..=255) and guards"
    )
    .unwrap();
    let arm = |pat| Arm { pat, guard: None };
    let mut arms = vec![
        arm(Pat::Range(0, 9)),
        arm(Pat::Range(20, 255)),
        arm(Pat::Range(5, 7)),
    ];
    let w = missing_case(BYTE, &arms).expect("10..=19 is missing");
    writeln!(
        out,
        "   0..=9 | 20..=255 | 5..=7        -> not covered: {}, unreachable arms: {:?}",
        show_pat(BYTE, &w),
        redundant_arms(BYTE, &arms)
    )
    .unwrap();
    assert_eq!(w, Pat::Range(10, 19));
    assert_eq!(redundant_arms(BYTE, &arms), [2]);
    arms.push(arm(Pat::Range(10, 19)));
    assert_eq!(missing_case(BYTE, &arms), None);
    // a guarded catch-all covers nothing, and does not make later arms redundant
    let arms = vec![
        Arm {
            pat: Pat::Wild,
            guard: Some(Guard { salt: 1 }),
        },
        arm(Pat::Ctor(0, vec![])),
    ];
    let w = missing_case(OPT, &arms).expect("a guard may be false");
    writeln!(
        out,
        "   _ if g | None                  -> not covered: {}, unreachable arms: {:?}",
        show_pat(OPT, &w),
        redundant_arms(OPT, &arms)
    )
    .unwrap();
    assert_eq!(show_pat(OPT, &w), "Some(_)");
    assert!(redundant_arms(OPT, &arms).is_empty());
    // a guard failing on the first alternative of an or-pattern must try the second
    let both = Pat::Ctor(0, vec![Pat::Or(vec![Pat::Bind(1), Pat::Wild]), Pat::Wild]);
    let v = Value::C(0, vec![Value::C(0, vec![]), Value::I(3)]);
    let rejects_bound = (0u64..)
        .map(|salt| Guard { salt })
        .find(|g| !g.holds(&vec![(1, Value::C(0, vec![]))]) && g.holds(&vec![]))
        .expect("such a guard exists");
    let arms = vec![Arm {
        pat: both,
        guard: Some(rejects_bound),
    }];
    let tree = compile_tree(&Matrix::new(PAIR, &arms), Heuristic::FirstColumn);
    assert_eq!(
        naive_match(&arms, &v),
        Some((0, vec![])),
        "the second alternative is tried after the guard fails on the first"
    );
    assert_eq!(run(&tree, &v, &mut 0), Some((0, vec![])));
    writeln!(
        out,
        "   or-pattern + guard             -> a failing guard moves on to the next alternative"
    )
    .unwrap();
    out
}
