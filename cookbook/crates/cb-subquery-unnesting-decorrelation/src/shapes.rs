//! SQL subquery shapes (scalar in WHERE or SELECT, EXISTS, NOT EXISTS, IN, NOT IN, ANY, ALL, LATERAL, LEFT LATERAL)
//! translated mechanically to naive dependent-join plans: the reference meaning the unnested plans must match.

use crate::expr::Expr::*;
use crate::expr::{AggFn, Expr, Op, cmp, col, lit, outer};
use crate::plan::Plan::*;
use crate::plan::{Kind, Plan, bx};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Shape {
    ScalarWhere(AggFn, Op), // WHERE r.b op (SELECT agg(s.d) FROM S WHERE <corr>)
    ScalarSelect(AggFn),    // SELECT r.*, (SELECT agg(s.d) ...)
    Exists,
    NotExists,
    In,
    NotIn,
    Any(Op),
    All(Op),
    Lateral,     // FROM R, LATERAL (SELECT c, d FROM S WHERE <corr>)
    LeftLateral, // FROM R LEFT JOIN LATERAL (...) ON true
}
pub(crate) const SHAPE_NAMES: [&str; 10] = [
    "scalar-where",
    "scalar-select",
    "exists",
    "not-exists",
    "in",
    "not-in",
    "any",
    "all",
    "lateral",
    "left-lateral",
];

/// The subquery body `SELECT .. FROM S [JOIN S] WHERE <corr> [AND d >= k] [UNION ALL ...]`.
#[derive(Clone)]
pub(crate) struct Body {
    pub(crate) corr: Expr,
    pub(crate) local: Option<i64>,
    pub(crate) union2: Option<Expr>,
    pub(crate) selfjoin: bool,
}

fn branch(corr: &Expr, local: Option<i64>, selfjoin: bool, proj: &[usize]) -> Plan {
    let mut f = vec![corr.clone()];
    if let Some(k) = local {
        f.push(cmp(Op::Ge, col(1), lit(k)));
    }
    let sel = Select(And(f), bx(Scan(1)));
    if selfjoin {
        // S s1 JOIN S s2 ON s1.d = s2.c: columns [c1, d1, c2, d2]; the body exposes s2's columns.
        let j = Join {
            kind: Kind::Inner,
            cond: cmp(Op::Eq, col(1), col(2)),
            l: bx(sel),
            r: bx(Scan(1)),
        };
        return Project(proj.iter().map(|&p| col(2 + p)).collect(), bx(j));
    }
    Project(proj.iter().map(|&p| col(p)).collect(), bx(sel))
}

fn body_plan(b: &Body, proj: &[usize]) -> Plan {
    let first = branch(&b.corr, b.local, b.selfjoin, proj);
    match &b.union2 {
        Some(c2) => Union(bx(first), bx(branch(c2, b.local, b.selfjoin, proj))),
        None => first,
    }
}

fn scalar(f: AggFn, input: Plan) -> Plan {
    Agg {
        group: vec![],
        aggs: vec![(f, col(0))],
        input: bx(input),
    }
}

/// The reference semantics: a dependent join per subquery, evaluated by re-execution.
pub(crate) fn naive_plan(shape: Shape, b: &Body) -> Plan {
    let dep = |kind, r| DepJoin {
        kind,
        l: bx(Scan(0)),
        r: bx(r),
    };
    let keep_ab = |p: Plan| Project(vec![col(0), col(1)], bx(p));
    // x op d, evaluated per body row with x = r.b (an outer reference): tri-valued, then aggregated.
    let quantified = |op: Op, f: AggFn| {
        let tri = Project(vec![cmp(op, outer(1), col(0))], bx(body_plan(b, &[1])));
        keep_ab(Select(
            cmp(Op::Eq, col(2), lit(1)),
            bx(dep(Kind::Inner, scalar(f, tri))),
        ))
    };
    match shape {
        Shape::ScalarWhere(f, op) => {
            let j = dep(Kind::Inner, scalar(f, body_plan(b, &[1])));
            keep_ab(Select(cmp(op, col(1), col(2)), bx(j)))
        }
        Shape::ScalarSelect(f) => dep(Kind::Inner, scalar(f, body_plan(b, &[1]))),
        Shape::Exists => dep(Kind::Semi, body_plan(b, &[1])),
        Shape::NotExists => dep(Kind::Anti, body_plan(b, &[1])),
        Shape::In => quantified(Op::Eq, AggFn::BoolOr),
        Shape::NotIn => quantified(Op::Ne, AggFn::BoolAnd), // NOT IN == ALL(<>)
        Shape::Any(op) => quantified(op, AggFn::BoolOr),
        Shape::All(op) => quantified(op, AggFn::BoolAnd),
        Shape::Lateral => dep(Kind::Inner, body_plan(b, &[0, 1])),
        Shape::LeftLateral => dep(Kind::Left, body_plan(b, &[0, 1])),
    }
}

pub(crate) fn eq_body() -> Body {
    Body {
        corr: cmp(Op::Eq, col(0), outer(0)),
        local: None,
        union2: None,
        selfjoin: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::has_depjoin;

    #[test]
    fn every_shape_starts_as_a_dependent_join() {
        let shapes = [
            Shape::ScalarWhere(AggFn::Max, Op::Lt),
            Shape::ScalarSelect(AggFn::Count),
            Shape::Exists,
            Shape::NotExists,
            Shape::In,
            Shape::NotIn,
            Shape::Any(Op::Gt),
            Shape::All(Op::Le),
            Shape::Lateral,
            Shape::LeftLateral,
        ];
        assert_eq!(shapes.len(), SHAPE_NAMES.len());
        for s in shapes {
            assert!(has_depjoin(&naive_plan(s, &eq_body())), "{s:?}");
        }
    }

    #[test]
    fn a_subquery_with_a_self_join_and_a_union_exposes_the_projected_columns() {
        let b = Body {
            selfjoin: true,
            union2: Some(cmp(Op::Eq, col(0), outer(1))),
            ..eq_body()
        };
        assert_eq!(body_plan(&b, &[0, 1]).arity(), 2);
        assert_eq!(body_plan(&b, &[1]).arity(), 1);
    }
}
