//! Sections 2 and 3 of the report: widening and narrowing on a counting loop, and the hand-written programs that
//! show which domain proves which check.

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::analyzer::{analyze, make_config, precision};
use crate::domains::{Itv, Par, Prod, Sign};
use crate::lang::{B, Chk, Cmp, Op, Prog, Stmt, cond, num, var};

/// The counting loop under four configurations: no widening, widening, widening with narrowing, and thresholds.
/// Returns the report's lines.
pub fn widening() -> String {
    let mut out = String::new();
    // i = 0; while (i < 100) i = i + 1
    let mut b = B::default();
    let init = b.assign(2, num(0));
    let inc = b.bin(Op::Add, var(2), num(1));
    let step = b.assign(2, inc);
    let p = Prog::new(
        vec![
            init,
            Stmt::While(cond(Cmp::Lt, var(2), num(100)), vec![step]),
        ],
        [(0, 0), (0, 0)],
    );
    writeln!(
        out,
        "  i = 0; while (i < 100) i = i + 1     (value of i at loop exit)"
    )
    .unwrap();
    for (label, th, narrow, widen) in [
        ("no widening (join only)", false, 0, false),
        ("widening to infinity    ", false, 0, true),
        ("widening + narrowing x2 ", false, 2, true),
        ("widening with thresholds", true, 0, true),
    ] {
        let (an, env) = analyze::<Itv>(&p, &make_config(&p, th, narrow, widen));
        let exit = env.map(|e| e[2]);
        writeln!(
            out,
            "    {label}: exit i = {exit:?}, fixpoint iterations {}, gave up (fuse) {}",
            an.iters, an.fuse_trips
        )
        .unwrap();
        if label.starts_with("no widening") {
            assert!(
                an.iters >= 100,
                "without widening the chain [0,0] < [0,1] < ... takes one step per value"
            );
        } else {
            assert_eq!(an.fuse_trips, 0);
        }
        if narrow > 0 || th {
            assert_eq!(exit, Some(Itv::R(100, 100)));
        }
    }
    out
}

/// The hand-written programs of the table, each with its name.
fn demo_programs() -> Vec<(&'static str, Prog)> {
    let mut out = vec![];
    // 1. sum the table: i < 8 is safe, i <= 8 is not
    for (name, op) in [
        ("sum table[0..8) with i < 8", Cmp::Lt),
        ("sum table[0..=8] with i <= 8", Cmp::Le),
    ] {
        let mut b = B::default();
        let init_i = b.assign(2, num(0));
        let init_s = b.assign(3, num(0));
        let ld = b.load(1, var(2));
        let add = b.bin(Op::Add, var(3), var(1));
        let acc = b.assign(3, add);
        let inc = b.bin(Op::Add, var(2), num(1));
        let step = b.assign(2, inc);
        out.push((
            name,
            Prog::new(
                vec![
                    init_i,
                    init_s,
                    Stmt::While(cond(op, var(2), num(8)), vec![ld, acc, step]),
                ],
                [(0, 0), (0, 0)],
            ),
        ));
    }
    // 2. divide by an odd number: only parity proves it
    let mut b = B::default();
    let m = b.bin(Op::Mul, var(0), num(2));
    let d = b.bin(Op::Add, m, num(1));
    let s1 = b.assign(2, d);
    let q = b.bin(Op::Div, num(100), var(2));
    let s2 = b.assign(3, q);
    out.push((
        "100 / (2*k + 1), k in [-5,5]",
        Prog::new(vec![s1, s2], [(-5, 5), (0, 0)]),
    ));
    // 3. product of inputs: depends on the input range
    for (name, hi) in [
        ("x * y with x,y in [0,1000]", 1000),
        ("x * y with x,y in [0,100000]", 100000),
    ] {
        let mut b = B::default();
        let p = b.bin(Op::Mul, var(0), var(1));
        let s = b.assign(2, p);
        out.push((name, Prog::new(vec![s], [(0, hi), (0, hi)])));
    }
    // 4. out[i] = i for i in 0..8 (store index proof needs the loop invariant)
    let mut b = B::default();
    let init = b.assign(2, num(0));
    let st = b.store(var(2), var(2));
    let inc = b.bin(Op::Add, var(2), num(1));
    let step = b.assign(2, inc);
    out.push((
        "out[i] = i, i in 0..8",
        Prog::new(
            vec![
                init,
                Stmt::While(cond(Cmp::Lt, var(2), num(8)), vec![st, step]),
            ],
            [(0, 0), (0, 0)],
        ),
    ));
    out
}

/// One row of the table: a program and, for interval, sign, parity and interval x parity, (checks proven, checks).
pub struct TableRow {
    pub name: &'static str,
    pub proven: [(usize, usize); 4],
}

/// Section 3: how many checks of each hand-written program each domain proves, with the narrative's spot checks.
pub fn domain_table() -> Vec<TableRow> {
    let mut rows = vec![];
    for (name, p) in demo_programs() {
        let cfg = make_config(&p, true, 2, true);
        let (a, _) = analyze::<Itv>(&p, &cfg);
        let (s, _) = analyze::<Sign>(&p, &cfg);
        let (q, _) = analyze::<Par>(&p, &cfg);
        let (r, _) = analyze::<Prod>(&p, &cfg);
        rows.push(TableRow {
            name,
            proven: [
                precision(&p, &a.alarms),
                precision(&p, &s.alarms),
                precision(&p, &q.alarms),
                precision(&p, &r.alarms),
            ],
        });
        // spot checks of the narrative
        let has = |an: &HashSet<(usize, Chk)>, c: Chk| an.iter().any(|(_, k)| *k == c);
        match name {
            "sum table[0..8) with i < 8" => {
                assert!(!has(&a.alarms, Chk::Oob), "intervals prove i in [0,7]")
            }
            "sum table[0..=8] with i <= 8" => {
                assert!(has(&a.alarms, Chk::Oob), "off-by-one must alarm")
            }
            "100 / (2*k + 1), k in [-5,5]" => {
                assert!(has(&a.alarms, Chk::Div), "interval [-9,11] contains 0");
                assert!(
                    !has(&q.alarms, Chk::Div) && !has(&r.alarms, Chk::Div),
                    "parity: 2k+1 is odd, never 0"
                );
            }
            "x * y with x,y in [0,1000]" => assert!(!has(&a.alarms, Chk::Ovf)),
            "x * y with x,y in [0,100000]" => assert!(has(&a.alarms, Chk::Ovf)),
            _ => {}
        }
    }
    rows
}
