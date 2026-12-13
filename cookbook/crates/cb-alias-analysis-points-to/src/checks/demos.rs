//! The four demos: one small program for each idea, where the more precise analysis gives a different answer.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::andersen::run_andersen;
use crate::constraints::gen_cons;
use crate::flow::run_flow;
use crate::ir::{B, Func, Prog, make_func, parse, show};
use crate::steensgaard::run_steens;

fn describe(prog: &Prog, k: usize, fs: bool) -> Vec<String> {
    let c = gen_cons(prog, k, fs);
    let r = run_andersen(&c, prog.nvars, true, true);
    let inv: HashMap<u32, (u32, u32)> = c.objs.iter().map(|(k, v)| (*v, *k)).collect();
    r.pts
        .iter()
        .enumerate()
        .map(|(x, s)| {
            let names: Vec<String> = s
                .iter()
                .map(|o| {
                    let (site, ctx) = inv[o];
                    if ctx == 0 {
                        format!("o{site}")
                    } else {
                        format!("o{site}@{ctx}")
                    }
                })
                .collect();
            format!("x{x}->{{{}}}", names.join(","))
        })
        .collect()
}
fn demo_program(src: &str, nvars: usize, funcs: Vec<usize>) -> Prog {
    let mut b = B::default();
    let funcs: Vec<Func> = funcs.into_iter().map(|k| make_func(k, &mut b)).collect();
    let body = parse(src, &mut b);
    Prog { nvars, funcs, body }
}

pub fn demo_unify() -> String {
    let mut out = String::new();
    writeln!(out, "-- Andersen vs Steensgaard: p=&a; q=&b; r=p; r=q").unwrap();
    let p = demo_program("x0 = new\nx1 = new\nx2 = x0\nx2 = x1", 3, vec![]);
    let c = gen_cons(&p, 0, true);
    let a = run_andersen(&c, 3, true, true);
    let (s, classes) = run_steens(&c, 3);
    writeln!(
        out,
        "   Andersen: {}   alias(x0,x1)={}",
        describe(&p, 0, true).join(" "),
        a.pairs.contains(&(0, 1))
    )
    .unwrap();
    writeln!(
        out,
        "   Steensgaard alias(x0,x1)={} (a and b were unified through r), {classes} classes",
        s.contains(&(0, 1))
    )
    .unwrap();
    assert!(!a.pairs.contains(&(0, 1)) && s.contains(&(0, 1)));
    out
}

pub fn demo_field() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "-- field sensitivity: box.0 = a; box.1 = b; x3 = box.0; x4 = box.1"
    )
    .unwrap();
    let p = demo_program(
        "x0 = new\nx1 = new\nx2 = new\nx2.0 = x0\nx2.1 = x1\nx3 = x2.0\nx4 = x2.1",
        5,
        vec![],
    );
    for fs in [true, false] {
        let r = run_andersen(&gen_cons(&p, 0, fs), 5, true, true);
        writeln!(
            out,
            "   field-sensitive={fs}: {}  alias(x3,x4)={}",
            describe(&p, 0, fs)[3..].join(" "),
            r.pairs.contains(&(3, 4))
        )
        .unwrap();
        assert_eq!(r.pairs.contains(&(3, 4)), !fs);
    }
    out
}

pub fn demo_context() -> String {
    let mut out = String::new();
    writeln!(out, "-- context sensitivity: x3 = id(x1); x4 = id(x2)").unwrap();
    let p = demo_program(
        "x1 = new\nx2 = new\nx3 = call f0(x1)\nx4 = call f0(x2)",
        5,
        vec![0],
    );
    for k in [0usize, 1] {
        let r = run_andersen(&gen_cons(&p, k, true), 5, true, true);
        writeln!(
            out,
            "   k={k}: {}  alias(x3,x4)={}",
            describe(&p, k, true)[3..].join(" "),
            r.pairs.contains(&(3, 4))
        )
        .unwrap();
        assert_eq!(r.pairs.contains(&(3, 4)), k == 0);
    }
    out
}

pub fn demo_strong() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "-- strong update: x2 = a; x2 = b;  box.0 = a; box.0 = b; x4 = box.0"
    )
    .unwrap();
    let p = demo_program(
        "x0 = new\nx1 = new\nx2 = x0\nx2 = x1\nx3 = new\nx3.0 = x0\nx3.0 = x1\nx4 = x3.0",
        5,
        vec![],
    );
    let fi = run_andersen(&gen_cons(&p, 0, true), 5, true, true);
    let fl = run_flow(&p);
    writeln!(out, "   flow-insensitive pairs: {:?}", fi.pairs).unwrap();
    writeln!(out, "   flow-sensitive   pairs: {:?}", fl.pairs).unwrap();
    assert!(
        fi.pairs.contains(&(0, 2)) && !fl.pairs.contains(&(0, 2)) && fl.pairs.contains(&(1, 2))
    );
    assert!(
        fi.pairs.contains(&(0, 4)) && !fl.pairs.contains(&(0, 4)) && fl.pairs.contains(&(1, 4))
    );
    let mut s = String::new();
    show(&p.body, 3, &mut s);
    assert!(s.contains("x3.0 = x1"));
    out
}
