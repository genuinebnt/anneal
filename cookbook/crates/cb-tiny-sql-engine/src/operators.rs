//! The volcano operators. Each implements `next() -> Result<Option<Row>>` and pulls from its child, so a `Limit`
//! stops the scan early. `Sort` and `Aggregate` are blocking: they read all their input before the first row.

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::ast::AggFn;
use crate::bind::{Bound, eval};
use crate::value::{Res, Row, Value, overflow};

pub(crate) trait Operator {
    fn next(&mut self) -> Res<Option<Row>>;
}

/// Shares the table's rows and copies one only when it is asked for, so LIMIT also saves the copying.
pub(crate) struct Scan {
    pub(crate) rows: Rc<Vec<Row>>,
    pub(crate) at: usize,
}
impl Operator for Scan {
    fn next(&mut self) -> Res<Option<Row>> {
        let row = self.rows.get(self.at).cloned();
        self.at += usize::from(row.is_some());
        Ok(row)
    }
}

pub(crate) struct Filter {
    pub(crate) child: Box<dyn Operator>,
    pub(crate) pred: Bound,
}
impl Operator for Filter {
    fn next(&mut self) -> Res<Option<Row>> {
        while let Some(row) = self.child.next()? {
            if eval(&self.pred, &row)? == Value::Bool(true) {
                return Ok(Some(row)); // NULL and false both reject the row
            }
        }
        Ok(None)
    }
}

/// A blocking operator: it must see every input row before it can emit the first one.
pub(crate) struct Sort {
    pub(crate) child: Box<dyn Operator>,
    pub(crate) key: usize,
    pub(crate) desc: bool,
    pub(crate) sorted: Option<std::vec::IntoIter<Row>>,
}
impl Operator for Sort {
    fn next(&mut self) -> Res<Option<Row>> {
        if self.sorted.is_none() {
            let mut all = vec![];
            while let Some(r) = self.child.next()? {
                all.push(r);
            }
            // sort_by is stable, and DESC reverses only the comparison, so ties keep their input order either way.
            all.sort_by(|a, b| {
                if self.desc {
                    b[self.key].cmp(&a[self.key])
                } else {
                    a[self.key].cmp(&b[self.key])
                }
            });
            self.sorted = Some(all.into_iter());
        }
        Ok(self.sorted.as_mut().and_then(Iterator::next))
    }
}

pub(crate) struct Limit {
    pub(crate) child: Box<dyn Operator>,
    pub(crate) left: usize,
}
impl Operator for Limit {
    fn next(&mut self) -> Res<Option<Row>> {
        if self.left == 0 {
            return Ok(None); // do not pull from the child: this is what makes LIMIT cheap on a lazy pipeline
        }
        self.left -= 1;
        self.child.next()
    }
}

pub(crate) struct Project {
    pub(crate) child: Box<dyn Operator>,
    pub(crate) exprs: Vec<Bound>,
}
impl Operator for Project {
    fn next(&mut self) -> Res<Option<Row>> {
        let Some(row) = self.child.next()? else {
            return Ok(None);
        };
        self.exprs
            .iter()
            .map(|e| eval(e, &row))
            .collect::<Res<Row>>()
            .map(Some)
    }
}

#[derive(Clone, Default)]
struct Acc {
    n: i64,
    sum: Option<i64>,
    ext: Option<Value>,
}
impl Acc {
    fn add(&mut self, f: AggFn, v: Option<&Value>) -> Res<()> {
        let Some(v) = v else {
            self.n += 1; // COUNT(*) counts rows, NULLs included
            return Ok(());
        };
        if *v == Value::Null {
            return Ok(()); // every other aggregate skips NULL inputs
        }
        self.n += 1;
        match (f, v) {
            (AggFn::Sum, Value::Int(i)) => {
                self.sum = Some(self.sum.unwrap_or(0).checked_add(*i).ok_or_else(overflow)?)
            }
            (AggFn::Min, x) if self.ext.as_ref().is_none_or(|e| x < e) => {
                self.ext = Some(x.clone())
            }
            (AggFn::Max, x) if self.ext.as_ref().is_none_or(|e| x > e) => {
                self.ext = Some(x.clone())
            }
            _ => {}
        }
        Ok(())
    }
    fn finish(&self, f: AggFn) -> Value {
        match f {
            AggFn::Count => Value::Int(self.n),
            AggFn::Sum => self.sum.map_or(Value::Null, Value::Int),
            AggFn::Min | AggFn::Max => self.ext.clone().unwrap_or(Value::Null),
        }
    }
}

pub(crate) enum Out {
    Group,
    Agg(usize),
}
pub(crate) struct Aggregate {
    pub(crate) child: Box<dyn Operator>,
    pub(crate) group: Option<usize>,
    pub(crate) aggs: Vec<(AggFn, Option<usize>)>, // (function, input column; None = COUNT(*))
    pub(crate) layout: Vec<Out>,
    pub(crate) out: Option<std::vec::IntoIter<Row>>,
}
impl Operator for Aggregate {
    fn next(&mut self) -> Res<Option<Row>> {
        if self.out.is_none() {
            // BTreeMap gives deterministic group order (NULL group first) without extra sorting code.
            let mut groups: BTreeMap<Value, Vec<Acc>> = BTreeMap::new();
            while let Some(row) = self.child.next()? {
                let key = self.group.map_or(Value::Null, |g| row[g].clone());
                let accs = groups
                    .entry(key)
                    .or_insert_with(|| vec![Acc::default(); self.aggs.len()]);
                for (acc, (f, col)) in accs.iter_mut().zip(&self.aggs) {
                    acc.add(*f, col.map(|c| &row[c]))?;
                }
            }
            if self.group.is_none() && groups.is_empty() {
                groups.insert(Value::Null, vec![Acc::default(); self.aggs.len()]);
                // SELECT COUNT(*) on no rows still yields one row
            }
            let rows: Vec<Row> = groups
                .iter()
                .map(|(key, accs)| {
                    self.layout
                        .iter()
                        .map(|o| match o {
                            Out::Group => key.clone(),
                            Out::Agg(i) => accs[*i].finish(self.aggs[*i].0),
                        })
                        .collect()
                })
                .collect();
            self.out = Some(rows.into_iter());
        }
        Ok(self.out.as_mut().and_then(Iterator::next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A child that counts how often it is pulled.
    struct Counted {
        left: i64,
        pulls: Rc<Cell<usize>>,
    }
    impl Operator for Counted {
        fn next(&mut self) -> Res<Option<Row>> {
            self.pulls.set(self.pulls.get() + 1);
            self.left -= 1;
            Ok((self.left >= 0).then(|| vec![Value::Int(self.left)]))
        }
    }

    #[test]
    fn limit_stops_pulling_once_it_has_enough() {
        let pulls = Rc::new(Cell::new(0));
        let child = Box::new(Counted {
            left: 1000,
            pulls: Rc::clone(&pulls),
        });
        let mut lim = Limit { child, left: 3 };
        let mut n = 0;
        while lim.next().unwrap().is_some() {
            n += 1;
        }
        assert_eq!((n, pulls.get()), (3, 3));
    }

    #[test]
    fn sort_is_stable_in_both_directions() {
        let rows: Vec<Row> = [(1, "a"), (0, "b"), (1, "c"), (0, "d")]
            .iter()
            .map(|(k, s)| vec![Value::Int(*k), Value::Text(s.to_string())])
            .collect();
        for (desc, want) in [(false, ["b", "d", "a", "c"]), (true, ["a", "c", "b", "d"])] {
            let scan = Box::new(Scan {
                rows: Rc::new(rows.clone()),
                at: 0,
            });
            let mut sort = Sort {
                child: scan,
                key: 0,
                desc,
                sorted: None,
            };
            let mut got = vec![];
            while let Some(r) = sort.next().unwrap() {
                got.push(r[1].to_string());
            }
            assert_eq!(got, want, "desc = {desc}");
        }
    }

    #[test]
    fn aggregates_skip_nulls_and_count_star_does_not() {
        let mut sum = Acc::default();
        let mut star = Acc::default();
        for v in [Value::Int(2), Value::Null, Value::Int(5)] {
            sum.add(AggFn::Sum, Some(&v)).unwrap();
            star.add(AggFn::Count, None).unwrap();
        }
        assert_eq!(sum.finish(AggFn::Sum), Value::Int(7));
        assert_eq!(sum.finish(AggFn::Count), Value::Int(2));
        assert_eq!(star.finish(AggFn::Count), Value::Int(3));
        assert_eq!(Acc::default().finish(AggFn::Max), Value::Null);
    }
}
