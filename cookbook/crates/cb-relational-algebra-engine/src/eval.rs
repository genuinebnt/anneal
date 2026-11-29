//! The evaluator, under BAG semantics. INTERSECT takes the minimum of the counts and EXCEPT subtracts them (monus);
//! division is set-based. `work` adds up the rows every operator emits: a crude but honest cost.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::plan::Plan::*;
use crate::plan::{AggFn, Plan};
use crate::relation::{Catalog, Db, Relation, Row, Schema, Value, pos};

fn counts(rows: &[Row]) -> HashMap<Row, usize> {
    let mut m = HashMap::new();
    for r in rows {
        *m.entry(r.clone()).or_insert(0) += 1;
    }
    m
}

/// `work` accumulates the number of rows every operator emitted: a crude but honest cost proxy.
pub(crate) fn eval(plan: &Plan, db: &Db, work: &mut u64) -> Relation {
    let rel = match plan {
        Scan(n) => db[n].clone(),
        Select(e, p) => {
            let r = eval(p, db, work);
            let rows = r
                .rows
                .iter()
                .filter(|row| e.eval(&r.schema, row) == Value::Bool(true))
                .cloned()
                .collect();
            Relation {
                schema: r.schema,
                rows,
            }
        }
        Project(cs, p) => {
            let r = eval(p, db, work);
            let idx: Vec<usize> = cs.iter().map(|c| pos(&r.schema, c).unwrap()).collect();
            Relation {
                schema: idx.iter().map(|&i| r.schema[i].clone()).collect(),
                rows: r
                    .rows
                    .iter()
                    .map(|row| idx.iter().map(|&i| row[i].clone()).collect())
                    .collect(),
            }
        }
        Rename(m, p) => {
            let mut r = eval(p, db, work);
            for (old, new) in m {
                let i = pos(&r.schema, old).unwrap();
                r.schema[i].0 = new.clone();
            }
            r
        }
        Distinct(p) => eval(p, db, work).distinct(),
        UnionAll(l, r) => {
            let (mut a, c) = (eval(l, db, work), eval(r, db, work));
            a.rows.extend(c.rows);
            a
        }
        Intersect(l, r) | Except(l, r) => {
            let (a, c) = (eval(l, db, work), eval(r, db, work));
            let mut right = counts(&c.rows);
            let take_if_present = matches!(plan, Intersect(..)); // min(m,n) for INTERSECT, max(m-n,0) for EXCEPT
            let rows = a
                .rows
                .into_iter()
                .filter(|row| match right.get_mut(row) {
                    Some(k) if *k > 0 => {
                        *k -= 1;
                        take_if_present
                    }
                    _ => !take_if_present,
                })
                .collect();
            Relation {
                schema: a.schema,
                rows,
            }
        }
        Cross(l, r) => {
            let (a, c) = (eval(l, db, work), eval(r, db, work));
            let rows = a
                .rows
                .iter()
                .flat_map(|x| {
                    c.rows
                        .iter()
                        .map(move |y| x.iter().chain(y).cloned().collect())
                })
                .collect();
            Relation {
                schema: a.schema.into_iter().chain(c.schema).collect(),
                rows,
            }
        }
        Join(e, l, r) => {
            let (a, c) = (eval(l, db, work), eval(r, db, work));
            let schema: Schema = a
                .schema
                .iter()
                .cloned()
                .chain(c.schema.iter().cloned())
                .collect();
            let mut rows = vec![];
            for x in &a.rows {
                for y in &c.rows {
                    let row: Row = x.iter().chain(y).cloned().collect();
                    if e.eval(&schema, &row) == Value::Bool(true) {
                        rows.push(row);
                    }
                }
            }
            Relation { schema, rows }
        }
        Semi(e, l, r) | Anti(e, l, r) => {
            let (a, c) = (eval(l, db, work), eval(r, db, work));
            let both: Schema = a
                .schema
                .iter()
                .cloned()
                .chain(c.schema.iter().cloned())
                .collect();
            let want = matches!(plan, Semi(..));
            let rows = a
                .rows
                .iter()
                .filter(|x| {
                    c.rows.iter().any(|y| {
                        e.eval(&both, &x.iter().chain(y).cloned().collect::<Vec<_>>())
                            == Value::Bool(true)
                    }) == want
                })
                .cloned()
                .collect();
            Relation {
                schema: a.schema,
                rows,
            }
        }
        Natural(l, r) => {
            let (a, c) = (eval(l, db, work), eval(r, db, work));
            let shared: Vec<(usize, usize)> = a
                .schema
                .iter()
                .enumerate()
                .filter_map(|(i, (n, _))| pos(&c.schema, n).ok().map(|j| (i, j)))
                .collect();
            let extra: Vec<usize> = (0..c.schema.len())
                .filter(|j| !shared.iter().any(|s| s.1 == *j))
                .collect();
            let mut table: HashMap<Row, Vec<&Row>> = HashMap::new(); // hash join on the shared columns
            for y in &c.rows {
                table
                    .entry(shared.iter().map(|&(_, j)| y[j].clone()).collect())
                    .or_default()
                    .push(y);
            }
            let mut rows = vec![];
            for x in &a.rows {
                let key: Row = shared.iter().map(|&(i, _)| x[i].clone()).collect();
                for y in table.get(&key).into_iter().flatten() {
                    rows.push(
                        x.iter()
                            .cloned()
                            .chain(extra.iter().map(|&j| y[j].clone()))
                            .collect(),
                    );
                }
            }
            Relation {
                schema: a
                    .schema
                    .iter()
                    .cloned()
                    .chain(extra.iter().map(|&j| c.schema[j].clone()))
                    .collect(),
                rows,
            }
        }
        Divide(l, r) => {
            // Set semantics: group the dividend by the kept columns; keep a group iff its divisor-part set covers the divisor.
            let (a, c) = (eval(l, db, work), eval(r, db, work));
            let div_idx: Vec<usize> = c
                .schema
                .iter()
                .map(|(n, _)| pos(&a.schema, n).unwrap())
                .collect();
            let keep: Vec<usize> = (0..a.schema.len())
                .filter(|i| !div_idx.contains(i))
                .collect();
            let need: BTreeSet<Row> = c.rows.iter().cloned().collect();
            let mut groups: BTreeMap<Row, BTreeSet<Row>> = BTreeMap::new();
            for x in &a.rows {
                groups
                    .entry(keep.iter().map(|&i| x[i].clone()).collect())
                    .or_default()
                    .insert(div_idx.iter().map(|&i| x[i].clone()).collect());
            }
            let rows = groups
                .into_iter()
                .filter(|(_, have)| need.is_subset(have))
                .map(|(k, _)| k)
                .collect();
            Relation {
                schema: keep.iter().map(|&i| a.schema[i].clone()).collect(),
                rows,
            }
        }
        Aggregate { group, aggs, input } => {
            let r = eval(input, db, work);
            let gi: Vec<usize> = group.iter().map(|g| pos(&r.schema, g).unwrap()).collect();
            let mut groups: BTreeMap<Row, Vec<&Row>> = BTreeMap::new();
            for row in &r.rows {
                groups
                    .entry(gi.iter().map(|&i| row[i].clone()).collect())
                    .or_default()
                    .push(row);
            }
            let schema = plan
                .schema(
                    &db.iter()
                        .map(|(k, v)| (k.clone(), v.schema.clone()))
                        .collect(),
                )
                .unwrap();
            let mut rows = vec![];
            for (key, members) in groups {
                let mut out = key;
                for (f, c, _) in aggs {
                    let vals: Vec<&Value> = if *f == AggFn::Count {
                        vec![]
                    } else {
                        let i = pos(&r.schema, c).unwrap();
                        members.iter().map(|m| &m[i]).collect()
                    };
                    out.push(match f {
                        AggFn::Count => Value::Int(members.len() as i64),
                        AggFn::Sum => Value::Int(
                            vals.iter()
                                .map(|v| if let Value::Int(i) = v { *i } else { 0 })
                                .sum(),
                        ),
                        AggFn::Min => (*vals.iter().min().unwrap()).clone(),
                        AggFn::Max => (*vals.iter().max().unwrap()).clone(),
                    });
                }
                rows.push(out);
            }
            Relation { schema, rows }
        }
    };
    *work += rel.rows.len() as u64;
    rel
}

pub(crate) fn run(plan: &Plan, db: &Db) -> Relation {
    eval(plan, db, &mut 0)
}
pub(crate) fn catalog(db: &Db) -> Catalog {
    db.iter()
        .map(|(k, v)| (k.clone(), v.schema.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{b, natural, scan};
    use crate::relation::Type;

    fn db(r: &[[i64; 2]], s: &[[i64; 2]]) -> Db {
        let mk = |names: [&str; 2], rows: &[[i64; 2]]| Relation {
            schema: names.iter().map(|n| (n.to_string(), Type::Int)).collect(),
            rows: rows
                .iter()
                .map(|r| r.iter().map(|&v| Value::Int(v)).collect())
                .collect(),
        };
        Db::from([
            ("R".to_string(), mk(["a", "b"], r)),
            ("S".to_string(), mk(["a", "b"], s)),
        ])
    }

    #[test]
    fn intersect_takes_the_minimum_count_and_except_subtracts() {
        let d = db(&[[1, 1], [1, 1], [1, 1], [2, 2]], &[[1, 1], [1, 1], [3, 3]]);
        let inter = run(&Intersect(b(scan("R")), b(scan("S"))), &d);
        let except = run(&Except(b(scan("R")), b(scan("S"))), &d);
        assert_eq!(inter.rows.len(), 2);
        assert_eq!(
            except.canon().1,
            vec![
                vec![Value::Int(1), Value::Int(1)],
                vec![Value::Int(2), Value::Int(2)]
            ]
        );
    }

    #[test]
    fn work_counts_the_rows_every_operator_emits() {
        let d = db(&[[1, 1], [2, 2]], &[[1, 1], [1, 1]]);
        let mut work = 0;
        let out = eval(&natural(scan("R"), scan("S")), &d, &mut work);
        assert_eq!(out.rows.len(), 2, "a natural join multiplies duplicates");
        assert_eq!(work, 2 + 2 + 2, "two scans and the join");
    }
}
