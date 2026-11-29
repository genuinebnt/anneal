//! Section 7: hints change the plan, never the answer, and an impossible hint falls back to the optimizer.

use crate::catalog::{T, U, gen_db};
use crate::optimizer::{Access, execute, optimise};
use crate::query::{Hint, Pred, Query};

pub fn section_hints() {
    println!("\n== 7. hints: forced access path and join build side ==");
    let db = gen_db(7);
    let base = Query {
        preds: vec![
            Pred {
                c: 0,
                lo: 9000,
                hi: 9100,
            },
            Pred {
                c: 1,
                lo: 0,
                hi: 900,
            },
        ],
        join: false,
        hints: vec![],
    };
    let free = optimise(&db, &base).0;
    let mut out = vec![];
    for hint in [Hint::Seq, Hint::Index(0), Hint::Index(1), Hint::Index(2)] {
        let q = Query {
            hints: vec![hint.clone()],
            ..base.clone()
        };
        let (plan, _, ignored) = optimise(&db, &q);
        let (c, w) = execute(&db, &q, plan);
        println!(
            "  {:<12} -> {:?}{} work {w:.0}, answer {c}",
            format!("{hint:?}"),
            plan.access,
            if ignored {
                " (hint not applicable: ignored)"
            } else {
                ""
            }
        );
        out.push((hint, plan, c, ignored));
    }
    let ans = execute(&db, &base, free).0;
    assert!(
        out.iter().all(|o| o.2 == ans),
        "hints must not change the answer"
    );
    assert_eq!(out[0].1.access, Access::Seq);
    assert_eq!(out[1].1.access, Access::Idx(0));
    assert_eq!(out[2].1.access, Access::Idx(1));
    assert!(
        out[3].3 && out[3].1.access == free.access,
        "an inapplicable INDEX hint falls back to the optimizer"
    );
    let j = Query {
        preds: vec![Pred { c: 1, lo: 5, hi: 8 }],
        join: true,
        hints: vec![],
    };
    let (pj, _, _) = optimise(&db, &j);
    let other = if pj.build == T { U } else { T };
    let jh = Query {
        hints: vec![Hint::Build(other)],
        ..j.clone()
    };
    let (ph, _, _) = optimise(&db, &jh);
    let (c1, w1) = execute(&db, &j, pj);
    let (c2, w2) = execute(&db, &jh, ph);
    println!(
        "  join: optimizer builds on {}, hint BUILD({}) builds on {}; work {w1:.0} vs {w2:.0}; same answer {c1}",
        if pj.build == T { "t" } else { "u" },
        if other == T { "t" } else { "u" },
        if ph.build == T { "t" } else { "u" }
    );
    assert_eq!(c1, c2);
    assert_eq!(ph.build, other);
}
