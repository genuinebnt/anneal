//! Seeded random databases (four small Int tables, tiny value domains so joins match often, empty relations allowed)
//! and, for one instance, a plan on which each rewrite rule must fire.

use crate::expr::{Expr, Op, and, bin, col, int};
use crate::plan::Plan::*;
use crate::plan::{AggFn, Plan, b, cross, natural, project, scan, select};
use crate::relation::{Db, Relation, Schema, Type, Value};
use crate::rules::{
    Rule, rule_cascade, rule_commute_select, rule_cross_to_join, rule_join_assoc,
    rule_join_commute, rule_merge, rule_push_project, rule_push_select, rule_select_through_agg,
};

pub(super) struct Rng(u64);
impl Rng {
    pub(super) fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

pub(super) fn random_db(rng: &mut Rng, max_rows: u64, dom: u64) -> Db {
    let mut db = Db::new();
    let mut table = |name: &str, cols: &[&str]| {
        let schema: Schema = cols.iter().map(|c| (c.to_string(), Type::Int)).collect();
        let rows = (0..rng.below(max_rows + 1))
            .map(|_| {
                cols.iter()
                    .map(|_| Value::Int(rng.below(dom) as i64))
                    .collect()
            })
            .collect();
        db.insert(name.into(), Relation { schema, rows });
    };
    table("R", &["a", "b"]);
    table("S", &["b", "c"]);
    table("T", &["c", "d"]);
    table("U", &["x", "y"]);
    db
}

pub(super) fn random_cmp(rng: &mut Rng, c: &str, dom: u64) -> Expr {
    let op = [Op::Eq, Op::Ne, Op::Lt, Op::Le, Op::Gt, Op::Ge][rng.below(6) as usize];
    bin(op, col(c), int(rng.below(dom) as i64))
}

/// (rule name, rule, plan on which the rule must fire) for the current random instance.
pub(super) fn shaped_cases(rng: &mut Rng, dom: u64) -> Vec<(&'static str, Rule, Plan)> {
    let k = |rng: &mut Rng, c: &str| random_cmp(rng, c, dom);
    let (p1, p2, p3, p4) = (k(rng, "a"), k(rng, "b"), k(rng, "c"), k(rng, "y"));
    vec![
        (
            "selection cascade",
            rule_cascade,
            select(and(p1.clone(), p2.clone()), scan("R")),
        ),
        (
            "selection merge",
            rule_merge,
            select(p1.clone(), select(p2.clone(), scan("R"))),
        ),
        (
            "selection commutation",
            rule_commute_select,
            select(p1.clone(), select(p2.clone(), scan("R"))),
        ),
        (
            "pushdown through cross",
            rule_push_select,
            select(
                and(and(p1.clone(), p4.clone()), bin(Op::Eq, col("a"), col("x"))),
                cross(scan("R"), scan("U")),
            ),
        ),
        (
            "pushdown through natural join",
            rule_push_select,
            select(and(p1.clone(), p3.clone()), natural(scan("R"), scan("S"))),
        ),
        (
            "pushdown through theta join",
            rule_push_select,
            select(
                p4.clone(),
                Join(bin(Op::Lt, col("a"), col("x")), b(scan("R")), b(scan("U"))),
            ),
        ),
        (
            "cross + select -> join",
            rule_cross_to_join,
            select(
                and(bin(Op::Eq, col("a"), col("x")), p2.clone()),
                cross(scan("R"), scan("U")),
            ),
        ),
        (
            "join commutativity (cross)",
            rule_join_commute,
            cross(scan("R"), scan("U")),
        ),
        (
            "join commutativity (natural)",
            rule_join_commute,
            natural(scan("R"), scan("S")),
        ),
        (
            "join commutativity (theta)",
            rule_join_commute,
            Join(bin(Op::Le, col("a"), col("x")), b(scan("R")), b(scan("U"))),
        ),
        (
            "associativity (cross)",
            rule_join_assoc,
            cross(cross(scan("R"), scan("U")), scan("T")),
        ),
        (
            "associativity (natural)",
            rule_join_assoc,
            natural(natural(scan("R"), scan("S")), scan("T")),
        ),
        (
            "projection pushdown (natural)",
            rule_push_project,
            project(&["a"], natural(scan("R"), scan("S"))),
        ),
        (
            "projection pushdown (cross)",
            rule_push_project,
            project(&["y", "a"], cross(scan("R"), scan("U"))),
        ),
        (
            "selection through aggregate",
            rule_select_through_agg,
            select(
                random_cmp(rng, "a", dom),
                Aggregate {
                    group: vec!["a".into()],
                    aggs: vec![
                        (AggFn::Sum, "b".into(), "sb".into()),
                        (AggFn::Count, "b".into(), "n".into()),
                    ],
                    input: b(scan("R")),
                },
            ),
        ),
    ]
}
