//! Every rewrite preserves the bag result on 500 random instances, and the optimizer's demo plan.

use std::collections::BTreeMap;

use super::random::{Rng, random_db, shaped_cases};
use crate::eval::{catalog, eval, run};
use crate::expr::{Op, bin, col, conj, int};
use crate::plan::{cross, project, scan, select};
use crate::relation::Value;
use crate::rules::{
    Rule, optimize, rule_cascade, rule_cross_to_join, rule_push_project, rule_push_select,
};

pub fn rewrite_test() {
    let mut rng = Rng::new(0xA17E_B2A0_0723_0001);
    let mut fired: BTreeMap<&str, usize> = BTreeMap::new();
    for inst in 0..500 {
        let dom = [2, 3, 5][inst % 3];
        let db = random_db(&mut rng, 8, dom);
        let cat = catalog(&db);
        for (name, rule, plan) in shaped_cases(&mut rng, dom) {
            plan.schema(&cat)
                .unwrap_or_else(|e| panic!("{name}: lhs ill-typed: {e}"));
            let out = rule(&plan, &cat).unwrap_or_else(|| panic!("rule {name} did not fire"));
            out.schema(&cat).unwrap_or_else(|e| {
                panic!("{name}: rewritten plan ill-typed: {e}\n{}", out.tree())
            });
            assert_eq!(
                run(&plan, &db).canon(),
                run(&out, &db).canon(),
                "rewrite `{name}` changed the BAG result\nbefore:\n{}after:\n{}",
                plan.tree(),
                out.tree()
            );
            *fired.entry(name).or_insert(0) += 1;
        }
    }
    println!(
        "500 random instances x {} rewrites preserve the bag result (canonical form: columns by name, rows sorted)",
        fired.len()
    );
}

pub fn optimizer_demo() {
    let mut rng = Rng::new(0xD3A0_0723_0003_0001);
    let db = random_db(&mut rng, 60, 25);
    let mut db = db;
    for t in ["R", "U", "T"] {
        // make the demo tables bigger than the random cap so the cross product visibly hurts
        let rel = db.get_mut(t).unwrap();
        while rel.rows.len() < 40 {
            rel.rows.push(vec![
                Value::Int(rng.below(25) as i64),
                Value::Int(rng.below(25) as i64),
            ]);
        }
    }
    let cat = catalog(&db);
    // SELECT a, d FROM R, U, T WHERE b = x AND y = c AND a < 5 AND d >= 20
    let pred = conj(vec![
        bin(Op::Eq, col("b"), col("x")),
        bin(Op::Eq, col("y"), col("c")),
        bin(Op::Lt, col("a"), int(5)),
        bin(Op::Ge, col("d"), int(20)),
    ])
    .unwrap();
    let naive = project(
        &["a", "d"],
        select(pred, cross(cross(scan("R"), scan("U")), scan("T"))),
    );
    let rules: [Rule; 4] = [
        rule_cascade,
        rule_push_select,
        rule_cross_to_join,
        rule_push_project,
    ];
    let opt = optimize(&naive, &cat, &rules);
    println!(
        "\nnaive plan:\n{}optimized plan:\n{}",
        naive.tree(),
        opt.tree()
    );
    let (mut w0, mut w1) = (0, 0);
    let (a, o) = (eval(&naive, &db, &mut w0), eval(&opt, &db, &mut w1));
    assert_eq!(
        a.canon(),
        o.canon(),
        "optimizer must preserve the bag result"
    );
    assert!(w1 < w0, "pushdown must reduce intermediate rows");
    println!(
        "result rows: {}   rows produced by all operators: naive {w0}, optimized {w1} ({:.0}x less)",
        a.rows.len(),
        w0 as f64 / w1.max(1) as f64
    );
    assert!(
        opt.tree().contains("⋈[") && !opt.tree().contains("×"),
        "every cross product became a keyed join"
    );
}
