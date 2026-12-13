//! Stage 4, physical operators and the cost model. SeqScan, IndexScan, Filter, Project, NestedLoop, HashJoin,
//! SortMergeJoin and Sort, each costed in page-fetch units. A `PlanSet` keeps the cheapest plan per output order
//! (the interesting orders).

use std::collections::BTreeMap;

use crate::catalog::{Catalog, ColRef};
use crate::estimate::bounds;
use crate::expr::Expr::*;
use crate::expr::{BinOp, Expr, and_all, col_lit, conjuncts};
use crate::logical::Logical as L;
use crate::logical::{Logical, lschema};
use crate::util::NULL;

const PAGE_ROWS: f64 = 100.0;
const SEQ_PAGE: f64 = 1.0;
pub(crate) const RAND_PAGE: f64 = 4.0;
const CPU_TUPLE: f64 = 0.01;
pub(crate) const CPU_OP: f64 = 0.0025;
const HASH_BUILD: f64 = 0.02;
const HASH_PROBE: f64 = 0.01;
const SORT_CMP: f64 = 0.005;
const INDEX_DESCENT: f64 = 3.0;

#[derive(Clone, Debug)]
pub(crate) enum Op {
    SeqScan(usize),
    IndexScan {
        t: usize,
        c: usize,
        lo: i64,
        hi: i64,
    },
    Filter(Expr),
    Project(Vec<ColRef>),
    Nlj(Option<Expr>),
    /// kids[0] = probe side, kids[1] = BUILD side (hashed).
    HashJoin {
        lk: ColRef,
        rk: ColRef,
        resid: Option<Expr>,
    },
    MergeJoin {
        lk: ColRef,
        rk: ColRef,
        resid: Option<Expr>,
    },
    Sort(ColRef),
}

/// A physical plan: an operator, its inputs, and the estimated rows and cost.
#[derive(Clone, Debug)]
pub struct Plan {
    pub(crate) op: Op,
    pub(crate) kids: Vec<Plan>,
    pub(crate) rows: f64,
    pub(crate) cost: f64,
    pub(crate) schema: Vec<ColRef>,
    /// Interesting order: the column the output is sorted by, if any.
    order: Option<ColRef>,
}

impl Plan {
    /// The estimated number of rows this plan returns (what EXPLAIN prints). Public so that tests can compare it with the truth.
    pub fn estimated_rows(&self) -> f64 {
        self.rows
    }
    /// The estimated cost of this plan in the cost model's units.
    pub fn estimated_cost(&self) -> f64 {
        self.cost
    }
}

pub(crate) fn pages(cat: &Catalog, t: usize) -> f64 {
    (cat.tables[t].rows as f64 / PAGE_ROWS).ceil().max(1.0)
}
pub(crate) fn full_schema(cat: &Catalog, t: usize) -> Vec<ColRef> {
    lschema(&L::Scan(t), cat)
}

pub(crate) fn seq_scan(cat: &Catalog, t: usize) -> Plan {
    let n = cat.tables[t].rows as f64;
    Plan {
        op: Op::SeqScan(t),
        kids: vec![],
        rows: n,
        cost: pages(cat, t) * SEQ_PAGE + n * CPU_TUPLE,
        schema: full_schema(cat, t),
        order: None,
    }
}

/// IndexScan over key range [lo, hi]: descend the tree, then fetch one random page per matching row (capped at the table's page count).
/// Cheap for few rows, worse than a sequential scan once matches approach ~pages/RAND_PAGE rows (the crossover shown in the demo).
pub(crate) fn index_scan(cat: &Catalog, t: usize, c: usize, lo: i64, hi: i64) -> Plan {
    let m = cat.tables[t].rows as f64 * cat.range_sel(ColRef { t, c }, lo, hi);
    let cost = (INDEX_DESCENT + m.min(pages(cat, t))) * RAND_PAGE + m * CPU_TUPLE;
    Plan {
        op: Op::IndexScan { t, c, lo, hi },
        kids: vec![],
        rows: m,
        cost,
        schema: full_schema(cat, t),
        order: Some(ColRef { t, c }),
    }
}

fn filter_plan(cat: &Catalog, input: Plan, conj: &[Expr]) -> Plan {
    if conj.is_empty() {
        return input;
    }
    let rows = input.rows * cat.sel_conj(conj);
    let cost = input.cost + input.rows * CPU_OP * conj.len() as f64;
    Plan {
        op: Op::Filter(and_all(conj)),
        schema: input.schema.clone(),
        order: input.order,
        rows,
        cost,
        kids: vec![input],
    }
}

pub(crate) fn project_plan(input: Plan, cols: &[ColRef]) -> Plan {
    let order = input.order.filter(|o| cols.contains(o));
    Plan {
        op: Op::Project(cols.to_vec()),
        rows: input.rows,
        cost: input.cost + input.rows * CPU_OP,
        schema: cols.to_vec(),
        order,
        kids: vec![input],
    }
}

fn sort_plan(input: Plan, key: ColRef) -> Plan {
    let n = input.rows.max(2.0);
    Plan {
        op: Op::Sort(key),
        rows: input.rows,
        cost: input.cost + n * n.log2() * SORT_CMP,
        schema: input.schema.clone(),
        order: Some(key),
        kids: vec![input],
    }
}

fn nlj_plan(l: Plan, r: Plan, pred: Option<Expr>, rows: f64) -> Plan {
    let cost = l.cost + r.cost + l.rows * r.rows * CPU_OP + rows * CPU_TUPLE;
    Plan {
        schema: [l.schema.clone(), r.schema.clone()].concat(),
        order: l.order,
        op: Op::Nlj(pred),
        rows,
        cost,
        kids: vec![l, r],
    }
}

/// All physical ways to join `l` (outer/probe) with `r` (inner/build) given the join predicates that span them. `rows` is the estimated output.
pub(crate) fn join_candidates(l: &Plan, r: &Plan, preds: &[Expr], rows: f64) -> Vec<Plan> {
    let schema = [l.schema.clone(), r.schema.clone()].concat();
    let equi = preds.iter().enumerate().find_map(|(i, p)| match p {
        Bin(BinOp::Eq, a, b) => match (&**a, &**b) {
            (Col(x), Col(y)) if l.schema.contains(x) && r.schema.contains(y) => Some((i, *x, *y)),
            (Col(x), Col(y)) if l.schema.contains(y) && r.schema.contains(x) => Some((i, *y, *x)),
            _ => None,
        },
        _ => None,
    });
    let all = (!preds.is_empty()).then(|| and_all(preds));
    let mut out = vec![nlj_plan(l.clone(), r.clone(), all, rows)];
    if let Some((i, lk, rk)) = equi {
        let rest: Vec<Expr> = preds
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, p)| p.clone())
            .collect();
        let resid = (!rest.is_empty()).then(|| and_all(&rest));
        let extra = if resid.is_some() { rows * CPU_OP } else { 0.0 };
        let hash_cost =
            l.cost + r.cost + r.rows * HASH_BUILD + l.rows * HASH_PROBE + rows * CPU_TUPLE + extra;
        out.push(Plan {
            op: Op::HashJoin {
                lk,
                rk,
                resid: resid.clone(),
            },
            kids: vec![l.clone(), r.clone()],
            rows,
            cost: hash_cost,
            schema: schema.clone(),
            order: None,
        });
        // INTERESTING ORDER: add a Sort only when the input is not already sorted on its join key.
        let side = |p: &Plan, k: ColRef| {
            if p.order == Some(k) {
                p.clone()
            } else {
                sort_plan(p.clone(), k)
            }
        };
        let (ls, rs) = (side(l, lk), side(r, rk));
        let cost = ls.cost + rs.cost + (ls.rows + rs.rows) * CPU_OP + rows * CPU_TUPLE + extra;
        out.push(Plan {
            op: Op::MergeJoin { lk, rk, resid },
            kids: vec![ls, rs],
            rows,
            cost,
            schema,
            order: Some(lk),
        });
    }
    out
}

/// The cheapest plan per output order. A plan with order X is only discarded by a cheaper plan with the SAME order,
/// because a pricier ordered plan may let a later merge join skip its sort.
#[derive(Clone, Default)]
pub(crate) struct PlanSet(pub(crate) BTreeMap<Option<ColRef>, Plan>);
impl PlanSet {
    pub(crate) fn of(plans: Vec<Plan>) -> Self {
        let mut s = PlanSet::default();
        plans.into_iter().for_each(|p| s.insert(p));
        s
    }
    pub(crate) fn insert(&mut self, p: Plan) {
        match self.0.get(&p.order) {
            Some(old) if old.cost <= p.cost => {}
            _ => {
                self.0.insert(p.order, p);
            }
        }
    }
    pub(crate) fn cheapest(&self) -> &Plan {
        self.0
            .values()
            .min_by(|a, b| a.cost.total_cmp(&b.cost))
            .expect("non-empty plan set")
    }
}

/// Sargable predicate analysis: merge `col op lit` conjuncts on one column into [lo, hi], remembering which conjuncts the index consumes.
fn sargable(conj: &[Expr], c: ColRef) -> Option<(i64, i64, Vec<usize>)> {
    let (mut lo, mut hi, mut used) = (NULL + 1, i64::MAX, vec![]);
    for (i, e) in conj.iter().enumerate() {
        if let Some((_, op, v)) = col_lit(e)
            .filter(|(cc, op, _)| *cc == c && !matches!(op, BinOp::Ne | BinOp::Add | BinOp::Mul))
        {
            let (l, h) = bounds(op, v);
            (lo, hi) = (lo.max(l), hi.min(h));
            used.push(i);
        }
    }
    (!used.is_empty()).then_some((lo, hi, used))
}

/// Access-path selection for one table: SeqScan+Filter versus an IndexScan per usable index (+ residual Filter).
pub(crate) fn leaf_plans(cat: &Catalog, t: usize, conj: &[Expr]) -> Vec<Plan> {
    let total = cat.tables[t].rows as f64
        * if conj.is_empty() {
            1.0
        } else {
            cat.sel_conj(conj)
        };
    let fix = |mut p: Plan| {
        p.rows = total;
        p
    };
    let mut out = vec![fix(filter_plan(cat, seq_scan(cat, t), conj))];
    for &c in &cat.tables[t].indexed {
        if let Some((lo, hi, used)) = sargable(conj, ColRef { t, c }) {
            let rest: Vec<Expr> = conj
                .iter()
                .enumerate()
                .filter(|(i, _)| !used.contains(i))
                .map(|(_, e)| e.clone())
                .collect();
            out.push(fix(filter_plan(cat, index_scan(cat, t, c, lo, hi), &rest)));
        }
    }
    out
}

pub(crate) fn cheapest_of(plans: Vec<Plan>) -> Plan {
    plans
        .into_iter()
        .min_by(|a, b| a.cost.total_cmp(&b.cost))
        .unwrap()
}

/// Unoptimised logical -> physical (SeqScan, NestedLoop, Filter on top). Used as the differential oracle and to cost rewrites.
pub(crate) fn naive_physical(l: &Logical, cat: &Catalog) -> Plan {
    match l {
        L::Scan(t) => seq_scan(cat, *t),
        L::Filter(p, x) => filter_plan(cat, naive_physical(x, cat), &conjuncts(p)),
        L::Cross(a, b) => {
            let (a, b) = (naive_physical(a, cat), naive_physical(b, cat));
            let rows = a.rows * b.rows;
            nlj_plan(a, b, None, rows)
        }
        L::Join(p, a, b) => {
            let (a, b) = (naive_physical(a, cat), naive_physical(b, cat));
            let rows = a.rows * b.rows * cat.sel(p);
            nlj_plan(a, b, Some(p.clone()), rows)
        }
        L::Project(c, x) => project_plan(naive_physical(x, cat), c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{make_db, spec};
    use crate::expr::{bin, col};

    #[test]
    fn a_plan_set_keeps_the_cheapest_plan_for_each_output_order() {
        let db = make_db(vec![spec(
            "t",
            &["k"],
            &[0],
            (0..1000).map(|i| vec![i]).collect(),
        )]);
        let seq = seq_scan(&db.cat, 0);
        let ix = index_scan(&db.cat, 0, 0, NULL + 1, i64::MAX); // sorted by k, but dearer
        assert!(ix.cost > seq.cost);
        let set = PlanSet::of(vec![seq.clone(), ix.clone(), seq.clone()]);
        assert_eq!(
            set.0.len(),
            2,
            "the dearer ordered plan survives: a merge join may want it"
        );
        assert_eq!(set.cheapest().cost, seq.cost);
    }

    #[test]
    fn the_cheapest_hash_join_builds_on_the_smaller_input() {
        let db = make_db(vec![
            spec(
                "big",
                &["k"],
                &[],
                (0..5000).map(|i| vec![i % 100]).collect(),
            ),
            spec("small", &["k"], &[], (0..100).map(|i| vec![i]).collect()),
        ]);
        let (big, small) = (seq_scan(&db.cat, 0), seq_scan(&db.cat, 1));
        let pred = [bin(BinOp::Eq, col(0, 0), col(1, 0))];
        let both: Vec<Plan> = join_candidates(&big, &small, &pred, 5000.0)
            .into_iter()
            .chain(join_candidates(&small, &big, &pred, 5000.0))
            .filter(|p| matches!(p.op, Op::HashJoin { .. }))
            .collect();
        let best = cheapest_of(both);
        assert_eq!(best.kids[1].rows, 100.0, "kids[1] is the build side");
    }
}
