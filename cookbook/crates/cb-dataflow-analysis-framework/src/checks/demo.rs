//! Part 1 of the report: one hand-written program through every analysis, with the facts at the start and end of
//! each block, and three facts about it that must hold.

use std::fmt::Write as _;

use crate::analyses::{AvailExprs, ConstProp, ExprInfo, Liveness, ReachingDefs, Sign, VeryBusy};
use crate::framework::{Analysis, Order, solve};
use crate::ir::{Cfg, Op, Opnd};
use crate::parser::parse_cfg;

fn demo_report<A: Analysis>(out: &mut String, a: &A, cfg: &Cfg) {
    let sol = solve(a, cfg, Order::Rpo);
    writeln!(out, "  {}:", a.name()).unwrap();
    for b in 0..cfg.n() {
        let (before, after) = if A::FORWARD {
            (&sol.ins[b], &sol.outs[b])
        } else {
            (&sol.outs[b], &sol.ins[b])
        };
        writeln!(
            out,
            "    b{b}: start {:<34} end {}",
            a.show(before),
            a.show(after)
        )
        .unwrap();
    }
}

const DEMO: &str = "
    b0: a = 1; b = input; c = a + b; br b b1 b2
    b1: d = a + b; a = 2; jump b3
    b2: d = a * b; jump b3
    b3: c = a + b; a = d + c; br a b0 b4
    b4: ret c
";

/// Runs the demo CFG through all six analyses and returns the report's first section.
pub fn demo() -> String {
    let mut out = String::new();
    let cfg = parse_cfg(DEMO);
    writeln!(
        out,
        "== demo CFG (b3 -> b0 is a back edge; `a + b` is computed in b0 and b3) =="
    )
    .unwrap();
    demo_report(&mut out, &ReachingDefs::new(&cfg), &cfg);
    demo_report(
        &mut out,
        &Liveness {
            ignore_term_uses: false,
        },
        &cfg,
    );
    demo_report(&mut out, &AvailExprs(ExprInfo::new(&cfg)), &cfg);
    demo_report(&mut out, &VeryBusy(ExprInfo::new(&cfg)), &cfg);
    demo_report(&mut out, &ConstProp, &cfg);
    demo_report(&mut out, &Sign, &cfg);
    // known facts about the demo: `a + b` is NOT available at the start of b3 (b1 redefines a) but IS very busy at the start of b1? (it is evaluated first thing)
    let ae = AvailExprs(ExprInfo::new(&cfg));
    let s = solve(&ae, &cfg, Order::Rpo);
    let ab = ae.0.idx[&(Op::Add, Opnd::V(0), Opnd::V(1))];
    assert_eq!(
        s.ins[3] >> ab & 1,
        0,
        "b1 kills a+b on one path, so it is not available at the join"
    );
    assert_eq!(
        s.ins[1] >> ab & 1,
        1,
        "a+b was computed in b0 and nothing killed it on the way to b1"
    );
    let vb = VeryBusy(ExprInfo::new(&cfg));
    let sv = solve(&vb, &cfg, Order::Rpo);
    assert_eq!(
        sv.outs[1] >> ab & 1,
        1,
        "b1 evaluates a+b first, so it is very busy at its start"
    );
    out
}
