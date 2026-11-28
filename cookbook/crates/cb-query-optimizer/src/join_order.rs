//! Stage 5b, join ordering: Selinger dynamic programming over bitmask subsets (bushy or left-deep), the greedy
//! GOO heuristic, and `optimize`, the whole pipeline from a query to a physical plan.

use std::collections::BTreeMap;

use crate::catalog::Catalog;
use crate::expr::col_refs;
use crate::join_graph::{Ctx, build_graph};
use crate::logical::{Query, naive_logical};
use crate::physical::{Plan, PlanSet, cheapest_of, project_plan};
use crate::rules::{PHASE1, rewrite};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Shape {
    LeftDeep,
    Bushy,
}

pub(crate) fn splits(mask: u32, shape: Shape) -> Vec<(u32, u32)> {
    match shape {
        // left-deep: composite outer + ONE base table inner
        Shape::LeftDeep => (0..32)
            .filter(|i| mask >> i & 1 == 1)
            .map(|i| (mask ^ (1 << i), 1 << i))
            .collect(),
        // bushy: every proper non-empty subset as the outer side (both orientations come for free)
        Shape::Bushy => {
            let mut v = Vec::new();
            let mut sub = (mask - 1) & mask;
            while sub > 0 {
                v.push((sub, mask ^ sub));
                sub = (sub - 1) & mask;
            }
            v
        }
    }
}

/// Selinger dynamic programming over subsets: best[S] = cheapest plan(s) joining exactly the tables in S, built from best[S1] x best[S2].
/// Optimal substructure holds because card(S) is fixed, once interesting orders are kept as separate entries.
pub(crate) fn dp(ctx: &Ctx, shape: Shape, cross: bool) -> Option<Plan> {
    let n = ctx.leaf.len();
    let mut sets: Vec<Option<PlanSet>> = vec![None; 1 << n];
    for i in 0..n {
        sets[1 << i] = Some(PlanSet::of(ctx.leaf[i].clone()));
    }
    for mask in 1..(1u32 << n) {
        if mask.count_ones() < 2 {
            continue;
        }
        let mut acc = PlanSet::default();
        for (s1, s2) in splits(mask, shape) {
            if let (Some(a), Some(b)) = (&sets[s1 as usize], &sets[s2 as usize]) {
                ctx.join_sets(s1, a, s2, b, cross, &mut acc);
            }
        }
        if !acc.0.is_empty() {
            sets[mask as usize] = Some(acc);
        }
    }
    sets[(1usize << n) - 1]
        .as_ref()
        .map(|s| s.cheapest().clone())
}

/// GOO (Greedy Operator Ordering): repeatedly join the pair of components whose result is SMALLEST. O(n^3), no optimality guarantee.
pub(crate) fn greedy(ctx: &Ctx) -> Plan {
    let mut comps: Vec<(u32, Plan)> = (0..ctx.leaf.len())
        .map(|i| (1u32 << i, cheapest_of(ctx.leaf[i].clone())))
        .collect();
    while comps.len() > 1 {
        let connected = |a: u32, b: u32| {
            ctx.g
                .edges
                .iter()
                .any(|e| e.mask & !(a | b) == 0 && e.mask & !a != 0 && e.mask & !b != 0)
        };
        let mut best: Option<(f64, usize, usize)> = None;
        for only_connected in [true, false] {
            for i in 0..comps.len() {
                for j in i + 1..comps.len() {
                    if only_connected && !connected(comps[i].0, comps[j].0) {
                        continue;
                    }
                    let c = ctx.card[(comps[i].0 | comps[j].0) as usize];
                    if best.is_none_or(|b| c < b.0) {
                        best = Some((c, i, j));
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
        let (_, i, j) = best.unwrap();
        let (mb, pb) = comps.remove(j);
        let (ma, pa) = comps.remove(i);
        let mut acc = PlanSet::default();
        ctx.join_sets(
            ma,
            &PlanSet::of(vec![pa.clone()]),
            mb,
            &PlanSet::of(vec![pb.clone()]),
            true,
            &mut acc,
        );
        ctx.join_sets(
            mb,
            &PlanSet::of(vec![pb]),
            ma,
            &PlanSet::of(vec![pa]),
            true,
            &mut acc,
        );
        comps.push((ma | mb, acc.cheapest().clone()));
    }
    comps.pop().unwrap().1
}

/// Table ids are bits of a u32, and the DP keeps a table of 2^n subsets whose split enumeration grows as 3^n.
const MAX_TABLE_ID: usize = 31;
const MAX_QUERY_TABLES: usize = 12;

/// What this planner can represent. A table may appear once only: columns are named by table id, so a self-join cannot be written.
fn check_query(q: &Query, cat: &Catalog) -> Result<(), String> {
    if q.tables.is_empty() || q.tables.len() > MAX_QUERY_TABLES {
        return Err(format!(
            "a query needs 1..={MAX_QUERY_TABLES} tables, got {}",
            q.tables.len()
        ));
    }
    for (i, &t) in q.tables.iter().enumerate() {
        if t > MAX_TABLE_ID || t >= cat.tables.len() {
            return Err(format!("unknown or unsupported table id {t}"));
        }
        if q.tables[..i].contains(&t) {
            return Err(format!(
                "table {t} appears twice (self-joins are not supported)"
            ));
        }
    }
    for c in col_refs(&q.pred).iter().chain(&q.out) {
        if !q.tables.contains(&c.t) || c.c >= cat.tables[c.t].cols.len() {
            return Err(format!("unknown column {}.{}", c.t, c.c));
        }
    }
    Ok(())
}

/// Full pipeline: rewrite -> join graph -> DP (bushy) -> Project on top.
pub fn optimize(q: &Query, cat: &Catalog) -> Result<Plan, String> {
    check_query(q, cat)?;
    let rewritten = rewrite(&naive_logical(q), &PHASE1, cat, &mut BTreeMap::new());
    let g = build_graph(&rewritten, cat);
    let ctx = Ctx::new(cat, &g);
    let best = dp(&ctx, Shape::Bushy, false)
        .or_else(|| dp(&ctx, Shape::Bushy, true))
        .expect("a plan exists");
    Ok(project_plan(best, &g.out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{make_db, spec};
    use crate::expr::{BinOp, Expr::Lit};
    use crate::expr::{bin, col};

    #[test]
    fn a_left_deep_split_always_has_one_base_table_on_the_right() {
        for (l, r) in splits(0b1111, Shape::LeftDeep) {
            assert_eq!(l | r, 0b1111);
            assert_eq!(r.count_ones(), 1, "{l:b} {r:b}");
        }
        assert!(splits(0b1111, Shape::Bushy).contains(&(0b0011, 0b1100)));
    }

    #[test]
    fn optimize_refuses_what_it_cannot_represent() {
        let db = make_db(vec![spec("t", &["x"], &[], vec![vec![1]])]);
        let q = |tables: Vec<usize>, out: Vec<crate::catalog::ColRef>| Query {
            tables,
            pred: Lit(1),
            out,
        };
        assert!(
            optimize(&q(vec![0, 0], vec![]), &db.cat)
                .unwrap_err()
                .contains("self-joins")
        );
        assert!(
            optimize(
                &q(vec![0], vec![crate::catalog::ColRef { t: 0, c: 5 }]),
                &db.cat
            )
            .is_err()
        );
        let ok = Query {
            tables: vec![0],
            pred: bin(BinOp::Eq, col(0, 0), Lit(1)),
            out: vec![],
        };
        assert!(optimize(&ok, &db.cat).is_ok());
    }
}
