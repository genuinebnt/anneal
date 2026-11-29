//! The oracle: as naive and as independent as possible. It materialises every operator's output, joins with a nested
//! loop and evaluates the unoptimised expressions. It defines the right answer for the differential test.

use std::collections::BTreeMap;

use crate::plan::{AggFn, Db, Plan, Query, TRUE, V, eval_ref};
use crate::runtime::sorted;

pub(crate) fn oracle_rows(p: &Plan, db: &Db, limit_spine: usize) -> Vec<Vec<V>> {
    match p {
        Plan::Scan(t) => {
            let t = &db[*t];
            (0..t.rows.min(limit_spine))
                .map(|i| t.cols.iter().map(|c| c[i]).collect())
                .collect()
        }
        Plan::Filter(c, e) => oracle_rows(c, db, limit_spine)
            .into_iter()
            .filter(|r| eval_ref(e, r) == TRUE)
            .collect(),
        Plan::Project(c, es) => oracle_rows(c, db, limit_spine)
            .iter()
            .map(|r| es.iter().map(|e| eval_ref(e, r)).collect())
            .collect(),
        Plan::Join {
            build,
            probe,
            build_key,
            probe_key,
        } => {
            let b = oracle_rows(build, db, usize::MAX);
            let mut out = vec![];
            for pr in oracle_rows(probe, db, limit_spine) {
                for br in &b {
                    if pr[*probe_key].is_some() && pr[*probe_key] == br[*build_key] {
                        let mut r = pr.clone();
                        r.extend_from_slice(br);
                        out.push(r);
                    }
                }
            }
            out
        }
    }
}
pub(crate) fn oracle(q: &Query, db: &Db) -> Vec<Vec<V>> {
    let rows = oracle_rows(&q.plan, db, usize::MAX);
    let Some(a) = &q.agg else { return sorted(rows) };
    let mut groups: BTreeMap<Vec<V>, Vec<Vec<V>>> = BTreeMap::new();
    if a.group.is_empty() {
        groups.insert(vec![], vec![]);
    }
    for r in rows {
        groups
            .entry(a.group.iter().map(|&g| r[g]).collect())
            .or_default()
            .push(r);
    }
    sorted(
        groups
            .into_iter()
            .map(|(mut k, members)| {
                for (f, e) in &a.aggs {
                    let vals: Vec<i64> = members.iter().filter_map(|r| eval_ref(e, r)).collect();
                    k.push(match f {
                        AggFn::CountStar => Some(members.len() as i64),
                        AggFn::Count => Some(vals.len() as i64),
                        AggFn::Sum => vals.iter().copied().reduce(i64::wrapping_add),
                        AggFn::Min => vals.iter().copied().min(),
                        AggFn::Max => vals.iter().copied().max(),
                    });
                }
                k
            })
            .collect(),
    )
}
