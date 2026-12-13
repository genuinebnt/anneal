//! The operators against independent naive implementations, the type checker, and where bags and sets differ.

use std::collections::BTreeMap;

use super::random::{Rng, random_db};
use crate::eval::run;
use crate::expr::{Expr, Op, and, bin, col, int, text};
use crate::plan::Plan::*;
use crate::plan::{AggFn, b, natural, project, scan};
use crate::relation::{Db, Relation, Row, Schema, Type, Value};

pub fn operator_test() {
    let mut rng = Rng::new(0x0BE2_A70B_0723_0002);
    for _ in 0..300 {
        let db = random_db(&mut rng, 9, 4);
        let (r, s) = (&db["R"], &db["S"]);
        // natural join vs nested loop
        let got = run(&natural(scan("R"), scan("S")), &db).canon().1;
        let mut want: Vec<Row> = vec![];
        for x in &r.rows {
            for y in &s.rows {
                if x[1] == y[0] {
                    want.push(vec![x[0].clone(), x[1].clone(), y[1].clone()]);
                }
            }
        }
        want.sort();
        assert_eq!(
            got, want,
            "natural join (columns a,b,c are already in name order)"
        );
        // bag intersect / except with a remove-first-match oracle
        let r2 = Relation {
            schema: r.schema.clone(),
            rows: (0..rng.below(8))
                .map(|_| {
                    vec![
                        Value::Int(rng.below(4) as i64),
                        Value::Int(rng.below(4) as i64),
                    ]
                })
                .collect(),
        };
        let mut db2 = db.clone();
        db2.insert("R2".into(), r2.clone());
        for (plan, take) in [
            (Intersect(b(scan("R")), b(scan("R2"))), true),
            (Except(b(scan("R")), b(scan("R2"))), false),
        ] {
            let mut pool = r2.rows.clone();
            let mut want = vec![];
            for x in &r.rows {
                let hit = pool
                    .iter()
                    .position(|y| y == x)
                    .map(|i| pool.remove(i))
                    .is_some();
                if hit == take {
                    want.push(x.clone());
                }
            }
            want.sort();
            assert_eq!(run(&plan, &db2).canon().1, want, "{}", plan.label());
        }
        // aggregation vs BTreeMap
        let agg = Aggregate {
            group: vec!["a".into()],
            aggs: vec![
                (AggFn::Count, "b".into(), "n".into()),
                (AggFn::Sum, "b".into(), "sb".into()),
                (AggFn::Min, "b".into(), "lo".into()),
                (AggFn::Max, "b".into(), "hi".into()),
            ],
            input: b(scan("R")),
        };
        let mut groups: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
        for x in &r.rows {
            if let (Value::Int(a), Value::Int(bv)) = (&x[0], &x[1]) {
                groups.entry(*a).or_default().push(*bv);
            }
        }
        let want: Vec<Row> = groups
            .iter()
            .map(|(a, v)| {
                vec![
                    Value::Int(*a),
                    Value::Int(v.len() as i64),
                    Value::Int(v.iter().sum()),
                    Value::Int(*v.iter().min().unwrap()),
                    Value::Int(*v.iter().max().unwrap()),
                ]
            })
            .collect();
        let got = run(&agg, &db).rows;
        assert_eq!(
            got, want,
            "aggregation (output groups come out in key order)"
        );
        // semi / anti partition R
        let pred = bin(Op::Eq, col("b"), col("sb"));
        let renamed = Rename(vec![("b".into(), "sb".into())], b(scan("S")));
        let semi = run(&Semi(pred.clone(), b(scan("R")), b(renamed.clone())), &db)
            .rows
            .len();
        let anti = run(&Anti(pred, b(scan("R")), b(renamed)), &db).rows.len();
        assert_eq!(
            semi + anti,
            r.rows.len(),
            "semi + anti join partition the left input"
        );
        // division == textbook derivation (on sets)
        let div = Divide(b(scan("R")), b(project(&["b"], scan("S"))));
        let pa = Distinct(b(project(&["a"], scan("R"))));
        let derived = Except(
            b(pa.clone()),
            b(Distinct(b(project(
                &["a"],
                Except(
                    b(Cross(b(pa), b(Distinct(b(project(&["b"], scan("S"))))))),
                    b(Distinct(b(scan("R")))),
                ),
            )))),
        );
        assert_eq!(
            run(&div, &db).distinct().canon(),
            run(&derived, &db).distinct().canon(),
            "division"
        );
    }
    println!(
        "operators == naive oracles on 300 instances: natural join, bag INTERSECT/EXCEPT, GROUP BY, semi/anti, division"
    );
}

pub fn type_test() {
    let schema: Schema = vec![("a".into(), Type::Int), ("name".into(), Type::Str)];
    let ok = [
        bin(Op::Lt, bin(Op::Add, col("a"), int(1)), int(5)),
        bin(Op::Eq, col("name"), text("bob")),
        and(
            bin(Op::Gt, col("a"), int(0)),
            Expr::Not(Box::new(bin(Op::Eq, col("name"), text("x")))),
        ),
    ];
    for e in &ok {
        assert_eq!(e.typecheck(&schema), Ok(Type::Bool), "{}", e.show(true));
    }
    let bad = [
        bin(Op::Add, col("a"), text("x")),
        bin(Op::Eq, col("a"), text("x")),
        and(col("a"), bin(Op::Lt, col("a"), int(1))),
        col("nope"),
    ];
    for e in &bad {
        assert!(
            e.typecheck(&schema).is_err(),
            "{} must be rejected",
            e.show(true)
        );
    }
    let row = vec![Value::Int(3), Value::Str("bob".into())];
    assert_eq!(ok[0].eval(&schema, &row), Value::Bool(true));
    assert_eq!(ok[1].eval(&schema, &row), Value::Bool(true));
    assert_eq!(ok[2].eval(&schema, &row), Value::Bool(true));
    println!(
        "type checker: 3 well-typed predicates accepted, 4 ill-typed rejected (e.g. `a + 'x'`, `a = 'x'`, unknown column)"
    );
}

pub fn set_vs_bag() {
    let mk = |rows: &[(i64, i64)]| Relation {
        schema: vec![("a".into(), Type::Int), ("b".into(), Type::Int)],
        rows: rows
            .iter()
            .map(|&(a, b)| vec![Value::Int(a), Value::Int(b)])
            .collect(),
    };
    let mut db = Db::new();
    db.insert("R".into(), mk(&[(1, 1), (1, 1), (2, 2)]));
    db.insert("S".into(), mk(&[(1, 1), (1, 1), (3, 3)]));
    let pb = run(&project(&["a"], scan("R")), &db);
    println!(
        "pi_a(R) as bag: {} rows, as set: {} rows",
        pb.rows.len(),
        pb.distinct().rows.len()
    );
    assert_eq!((pb.rows.len(), pb.distinct().rows.len()), (3, 2));
    let u = run(&UnionAll(b(scan("R")), b(scan("S"))), &db);
    println!(
        "R UNION ALL S: {} rows; as sets (UNION): {} rows",
        u.rows.len(),
        u.distinct().rows.len()
    );
    assert_eq!((u.rows.len(), u.distinct().rows.len()), (6, 3));
    // Intersection vs natural join on identical schemas: equal as sets, different as bags.
    let inter = run(&Intersect(b(scan("R")), b(scan("S"))), &db);
    let join = run(&natural(scan("R"), scan("S")), &db);
    println!(
        "R INTERSECT S: {} rows (min of counts 2,2); R NATURAL JOIN S: {} rows (product 2*2); as sets both have {}",
        inter.rows.len(),
        join.rows.len(),
        join.distinct().rows.len()
    );
    assert_ne!(
        inter.canon(),
        join.canon(),
        "bag semantics: the 'intersection = natural join' law fails"
    );
    assert_eq!(
        inter.distinct().canon(),
        join.distinct().canon(),
        "set semantics: the law holds"
    );
}
