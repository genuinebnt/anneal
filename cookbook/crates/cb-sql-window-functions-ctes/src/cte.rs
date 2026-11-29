//! Common table expressions over integer tables.
//!
//! - [`Query`] and [`eval_query`]: a tiny query tree (scan, filter, project, hash join, union all, distinct, sum by).
//! - [`with_ctes`]: `WITH name AS (...)`, each CTE either MATERIALISED once or inlined at every reference.
//! - [`recursive_cte`]: `WITH RECURSIVE` as a least fixpoint, NAIVE (step sees all of t) or SEMI-NAIVE (step sees
//!   only last round's new rows). UNION dedups, so cycles end; UNION ALL needs a terminating condition, and an
//!   iteration cap reports one that never comes.

use std::collections::{BTreeMap, HashMap, HashSet};

/// A row of non-null integers, for the CTE examples.
pub(crate) type IRow = Vec<i64>;

/// A query plan over named tables and CTEs.
#[derive(Clone, Debug)]
pub enum Query {
    Scan(String),
    FilterGt(Box<Query>, usize, i64), // WHERE col > k
    Project(Box<Query>, Vec<usize>),
    JoinEq(Box<Query>, Box<Query>, usize, usize), // l JOIN r ON l.c1 = r.c2, output = l cols ++ r cols
    UnionAll(Box<Query>, Box<Query>),
    Distinct(Box<Query>),
    SumBy(Box<Query>, usize, usize), // SELECT g, SUM(v) ... GROUP BY g
}
/// The base tables, the CTEs in scope, and how often a base table was scanned.
#[derive(Default)]
pub struct Env {
    pub tables: HashMap<String, Vec<IRow>>,
    ctes: HashMap<String, Vec<IRow>>, // materialised CTE results
    inline: HashMap<String, Query>,   // CTE definitions to re-evaluate at every reference
    pub(crate) base_scans: usize,     // how often a real table was read: shows materialisation
}
/// Evaluates `q`. A `Scan` reads a materialised CTE, else re-evaluates an inlined one, else reads a base table.
fn eval_query(q: &Query, env: &mut Env) -> Vec<IRow> {
    match q {
        Query::Scan(n) => {
            if let Some(r) = env.ctes.get(n) {
                return r.clone();
            }
            if let Some(def) = env.inline.get(n).cloned() {
                return eval_query(&def, env);
            }
            env.base_scans += 1;
            env.tables[n].clone()
        }
        Query::FilterGt(q, c, k) => eval_query(q, env)
            .into_iter()
            .filter(|r| r[*c] > *k)
            .collect(),
        Query::Project(q, cs) => eval_query(q, env)
            .into_iter()
            .map(|r| cs.iter().map(|&c| r[c]).collect())
            .collect(),
        Query::JoinEq(l, r, lc, rc) => {
            let (l, r) = (eval_query(l, env), eval_query(r, env));
            let mut idx: HashMap<i64, Vec<&IRow>> = HashMap::new();
            for y in &r {
                idx.entry(y[*rc]).or_default().push(y);
            }
            l.iter()
                .flat_map(|x| {
                    idx.get(&x[*lc])
                        .into_iter()
                        .flatten()
                        .map(move |y| x.iter().chain(y.iter()).copied().collect())
                })
                .collect()
        }
        Query::UnionAll(a, b) => {
            let mut v = eval_query(a, env);
            v.extend(eval_query(b, env));
            v
        }
        Query::Distinct(q) => {
            let mut seen = HashSet::new();
            eval_query(q, env)
                .into_iter()
                .filter(|r| seen.insert(r.clone()))
                .collect()
        }
        Query::SumBy(q, g, v) => {
            let mut m: BTreeMap<i64, i64> = BTreeMap::new();
            for r in eval_query(q, env) {
                *m.entry(r[*g]).or_insert(0) += r[*v];
            }
            m.into_iter().map(|(k, s)| vec![k, s]).collect()
        }
    }
}
/// WITH name AS (def), ... main. `materialize` = evaluate each CTE once (PostgreSQL's MATERIALIZED); otherwise inline per reference.
pub fn with_ctes(
    defs: &[(&str, Query)],
    main: &Query,
    env: &mut Env,
    materialize: bool,
) -> Vec<IRow> {
    for (name, def) in defs {
        if materialize {
            let r = eval_query(def, env); // may reference earlier CTEs
            env.ctes.insert(name.to_string(), r);
        } else {
            env.inline.insert(name.to_string(), def.clone());
        }
    }
    let r = eval_query(main, env);
    env.ctes.clear();
    env.inline.clear();
    r
}

/// The work of a fixpoint: rounds, and rows handed to the recursive term.
#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct FixStats {
    pub(crate) iterations: usize,
    pub(crate) step_input_rows: usize, // total rows handed to the recursive term: the work measure semi-naive reduces
}
/// WITH RECURSIVE t AS (base UNION [ALL] step(t)). `step` sees the delta (semi-naive) or all of t (naive).
pub(crate) fn recursive_cte(
    base: Vec<IRow>,
    step: &dyn Fn(&[IRow]) -> Vec<IRow>,
    distinct: bool,
    semi_naive: bool,
    max_iter: usize,
) -> Result<(Vec<IRow>, FixStats), String> {
    let mut st = FixStats::default();
    if !distinct {
        assert!(semi_naive, "UNION ALL is only defined through the delta");
        let (mut all, mut delta) = (base.clone(), base);
        while !delta.is_empty() {
            st.iterations += 1;
            if st.iterations > max_iter {
                return Err(format!(
                    "UNION ALL did not converge within {max_iter} iterations (cycle without a terminating condition?)"
                ));
            }
            st.step_input_rows += delta.len();
            delta = step(&delta);
            all.extend(delta.iter().cloned());
        }
        return Ok((all, st));
    }
    let mut seen: HashSet<IRow> = HashSet::new();
    let mut all: Vec<IRow> = vec![];
    let mut delta: Vec<IRow> = base
        .into_iter()
        .filter(|r| seen.insert(r.clone()))
        .collect();
    all.extend(delta.iter().cloned());
    while !delta.is_empty() {
        st.iterations += 1;
        let input: &[IRow] = if semi_naive { &delta } else { &all };
        st.step_input_rows += input.len();
        let new = step(input);
        delta = new.into_iter().filter(|r| seen.insert(r.clone())).collect(); // keep only rows not derived before
        all.extend(delta.iter().cloned());
    }
    Ok((all, st))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Env {
        let mut env = Env::default();
        env.tables.insert(
            "t".into(),
            vec![vec![1, 0, 5], vec![2, 0, 9], vec![3, 1, 7]],
        );
        env
    }

    #[test]
    fn a_cte_referenced_twice_is_scanned_once_when_materialised() {
        let big = Query::FilterGt(Box::new(Query::Scan("t".into())), 2, 6);
        let main = Query::JoinEq(
            Box::new(Query::Scan("big".into())),
            Box::new(Query::Scan("big".into())),
            1,
            1,
        );
        let (mut a, mut b) = (env(), env());
        let mat = with_ctes(&[("big", big.clone())], &main, &mut a, true);
        let inl = with_ctes(&[("big", big)], &main, &mut b, false);
        assert_eq!(mat, inl);
        assert_eq!(
            mat.len(),
            2,
            "rows 2 and 3 survive the filter and each joins only itself"
        );
        assert_eq!((a.base_scans, b.base_scans), (1, 2));
    }

    #[test]
    fn semi_naive_and_naive_reach_the_same_fixpoint() {
        // WITH RECURSIVE n AS (SELECT 1 UNION SELECT n + 1 FROM n WHERE n < 10)
        let step = |rows: &[IRow]| {
            rows.iter()
                .filter(|r| r[0] < 10)
                .map(|r| vec![r[0] + 1])
                .collect()
        };
        let (semi, s) = recursive_cte(vec![vec![1]], &step, true, true, 100).unwrap();
        let (naive, n) = recursive_cte(vec![vec![1]], &step, true, false, 100).unwrap();
        assert_eq!(semi, (1..=10).map(|i| vec![i]).collect::<Vec<_>>());
        assert_eq!(semi, naive);
        assert!(
            s.step_input_rows < n.step_input_rows,
            "semi-naive feeds only the new rows"
        );
    }

    #[test]
    fn union_all_over_a_cycle_hits_the_iteration_cap() {
        let step = |rows: &[IRow]| rows.iter().map(|r| vec![1 - r[0]]).collect();
        assert!(recursive_cte(vec![vec![0]], &step, false, true, 20).is_err());
        let (rows, _) = recursive_cte(vec![vec![0]], &step, true, true, 20).unwrap();
        assert_eq!(rows.len(), 2, "UNION dedups, so the cycle ends");
    }
}
