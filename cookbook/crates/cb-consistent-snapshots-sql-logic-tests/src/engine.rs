//! Storage and the two engines: a naive nested-loop REFERENCE, and an OPTIMISED engine with hash join and predicate
//! pushdown, where the two injected bugs (`Bug`) live.

use std::collections::{BTreeSet, HashMap};

use crate::parser::parse;
use crate::sql::{Coverage, Expr, Op, Row, Select, Stmt, Val, eval};

#[derive(Clone, Default, Debug)]
pub(crate) struct Table {
    pub(crate) cols: Vec<String>, // qualified: "t.a"
    pub(crate) rows: Vec<Row>,
}
#[derive(Clone, Default, Debug)]
pub(crate) struct Db {
    pub(crate) tables: HashMap<String, Table>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Bug {
    None,
    PushBelowLeftJoin,
    PushedNullIsTrue,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Engine {
    Reference,
    Optimised(Bug),
}
impl Db {
    fn table(&self, n: &str) -> Result<&Table, String> {
        self.tables
            .get(n)
            .ok_or_else(|| format!("no such table: {n}"))
    }
    pub(crate) fn execute(&mut self, sql: &str, engine: Engine) -> Result<Vec<Row>, String> {
        match parse(sql)? {
            Stmt::Create(n, cols) => {
                if self.tables.contains_key(&n) {
                    return Err(format!("table {n} already exists"));
                }
                let cols = cols.iter().map(|c| format!("{n}.{c}")).collect();
                self.tables.insert(n, Table { cols, rows: vec![] });
                Ok(vec![])
            }
            Stmt::Insert(n, rows) => {
                let t = self
                    .tables
                    .get_mut(&n)
                    .ok_or_else(|| format!("no such table: {n}"))?;
                if let Some(bad) = rows.iter().find(|r| r.len() != t.cols.len()) {
                    return Err(format!(
                        "expected {} values, got {}",
                        t.cols.len(),
                        bad.len()
                    ));
                }
                t.rows.extend(rows); // all-or-nothing: validated before the first row is added
                Ok(vec![])
            }
            Stmt::Select(q) => self.select(&q, engine, &mut Coverage::new()),
        }
    }
    pub(crate) fn select(
        &self,
        q: &Select,
        engine: Engine,
        cov: &mut Coverage,
    ) -> Result<Vec<Row>, String> {
        match engine {
            Engine::Reference => self.reference(q, cov),
            Engine::Optimised(bug) => self.optimised(q, bug, cov),
        }
    }
    /// The textbook semantics, as directly as possible: FROM, then JOIN by nested loop, then WHERE, then SELECT.
    fn reference(&self, q: &Select, cov: &mut Coverage) -> Result<Vec<Row>, String> {
        let left = self.table(&q.from)?;
        let (mut cols, mut rows) = (left.cols.clone(), left.rows.clone());
        if let Some(j) = &q.join {
            let right = self.table(&j.table)?;
            cols.extend(right.cols.clone());
            let mut out = vec![];
            for l in &rows {
                let mut matched = false;
                for r in &right.rows {
                    let both: Row = l.iter().chain(r).copied().collect();
                    if truthy(eval(&j.on, &cols, &both, cov)?) {
                        matched = true;
                        out.push(both);
                    }
                }
                if !matched && j.left_outer {
                    out.push(
                        l.iter()
                            .copied()
                            .chain(std::iter::repeat_n(None, right.cols.len()))
                            .collect(),
                    );
                }
            }
            rows = out;
        }
        filter_project(q.filter.iter().collect(), &q.items, &cols, rows, cov)
    }
    /// Predicate pushdown + hash join for `left.x = right.y` conditions.
    fn optimised(&self, q: &Select, bug: Bug, cov: &mut Coverage) -> Result<Vec<Row>, String> {
        let mut conjuncts = vec![];
        if let Some(f) = &q.filter {
            split_and(f, &mut conjuncts);
        }
        let left = self.table(&q.from)?;
        let right = q.join.as_ref().map(|j| self.table(&j.table)).transpose()?;
        // Rule 1: a conjunct that mentions only one input may move below the join, IF that preserves semantics.
        let (mut push_l, mut push_r, mut residual) = (vec![], vec![], vec![]);
        for c in conjuncts {
            let mut used = BTreeSet::new();
            c.tables(&mut used);
            let only = |t: &str| used.len() == 1 && used.contains(t);
            if only(&q.from) {
                cov.insert("rule:push-left".into());
                push_l.push(c);
            } else if q
                .join
                .as_ref()
                .is_some_and(|j| only(&j.table) && (!j.left_outer || bug == Bug::PushBelowLeftJoin))
            {
                cov.insert(format!(
                    "rule:push-right outer={}",
                    q.join.as_ref().unwrap().left_outer
                ));
                push_r.push(c);
            } else {
                cov.insert("rule:residual".into());
                residual.push(c);
            }
        }
        let scan = |t: &Table, preds: &[&Expr], cov: &mut Coverage| -> Result<Vec<Row>, String> {
            let mut out = vec![];
            'rows: for row in &t.rows {
                for p in preds {
                    let v = eval(p, &t.cols, row, cov)?;
                    let keep = if bug == Bug::PushedNullIsTrue {
                        v != Some(0)
                    } else {
                        truthy(v)
                    };
                    if !keep {
                        continue 'rows;
                    }
                }
                out.push(row.clone());
            }
            Ok(out)
        };
        let mut rows = scan(left, &push_l, cov)?;
        let mut cols = left.cols.clone();
        if let (Some(j), Some(rt)) = (&q.join, right) {
            let rrows = scan(rt, &push_r, cov)?;
            cols.extend(rt.cols.clone());
            // Rule 2: equi-join -> hash join. NULL keys never match, so they are neither built nor probed.
            let mut keys = None;
            if let Expr::Bin(Op::Eq, a, b) = &j.on
                && let (Expr::Col(a), Expr::Col(b)) = (a.as_ref(), b.as_ref())
            {
                let pos = |t: &Table, c: &str| t.cols.iter().position(|x| x == c);
                keys = match (pos(left, a), pos(rt, b), pos(left, b), pos(rt, a)) {
                    (Some(l), Some(r), _, _) | (_, _, Some(l), Some(r)) => Some((l, r)),
                    _ => None,
                };
            }
            let mut index: HashMap<i64, Vec<usize>> = HashMap::new();
            if let Some((_, rk)) = keys {
                cov.insert(format!("rule:hash-join outer={}", j.left_outer));
                for (i, r) in rrows.iter().enumerate() {
                    if let Some(k) = r[rk] {
                        index.entry(k).or_default().push(i);
                    }
                }
            } else {
                cov.insert(format!("rule:nested-loop outer={}", j.left_outer));
            }
            let all: Vec<usize> = (0..rrows.len()).collect();
            let mut out = vec![];
            for l in &rows {
                let candidates: &[usize] = match keys {
                    Some((lk, _)) => l[lk].and_then(|k| index.get(&k)).map_or(&[], |v| v),
                    None => &all,
                };
                let before = out.len();
                for &i in candidates {
                    let both: Row = l.iter().chain(&rrows[i]).copied().collect();
                    if keys.is_some() || truthy(eval(&j.on, &cols, &both, cov)?) {
                        out.push(both);
                    }
                }
                if out.len() == before && j.left_outer {
                    cov.insert("op:null-padded row".into());
                    out.push(
                        l.iter()
                            .copied()
                            .chain(std::iter::repeat_n(None, rt.cols.len()))
                            .collect(),
                    );
                }
            }
            rows = out;
        }
        filter_project(residual, &q.items, &cols, rows, cov)
    }
}
pub(crate) fn truthy(v: Val) -> bool {
    v.is_some_and(|x| x != 0)
}
fn split_and<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
    match e {
        Expr::Bin(Op::And, a, b) => {
            split_and(a, out);
            split_and(b, out);
        }
        other => out.push(other),
    }
}
fn filter_project(
    preds: Vec<&Expr>,
    items: &Option<Vec<Expr>>,
    cols: &[String],
    rows: Vec<Row>,
    cov: &mut Coverage,
) -> Result<Vec<Row>, String> {
    let mut out = vec![];
    'rows: for row in rows {
        for p in &preds {
            if !truthy(eval(p, cols, &row, cov)?) {
                continue 'rows;
            }
        }
        out.push(match items {
            None => row,
            Some(es) => es
                .iter()
                .map(|e| eval(e, cols, &row, cov))
                .collect::<Result<_, _>>()?,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        let mut db = Db::default();
        for sql in [
            "CREATE TABLE t(a, b)",
            "INSERT INTO t VALUES (NULL, 3), (1, 2)",
            "CREATE TABLE u(a, c)",
            "INSERT INTO u VALUES (1, 9)",
        ] {
            db.execute(sql, Engine::Reference).unwrap();
        }
        db
    }

    #[test]
    fn a_left_join_pads_the_missing_side_with_null() {
        let rows = db()
            .execute(
                "SELECT * FROM t LEFT JOIN u ON t.a = u.a",
                Engine::Reference,
            )
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.contains(&vec![None, Some(3), None, None]));
    }

    #[test]
    fn the_injected_bug_keeps_a_row_whose_predicate_is_null() {
        let sql = "SELECT * FROM t WHERE t.a";
        let mut d = db();
        assert_eq!(d.execute(sql, Engine::Reference).unwrap().len(), 1);
        assert_eq!(
            d.execute(sql, Engine::Optimised(Bug::None)).unwrap().len(),
            1
        );
        assert_eq!(
            d.execute(sql, Engine::Optimised(Bug::PushedNullIsTrue))
                .unwrap()
                .len(),
            2
        );
    }
}
