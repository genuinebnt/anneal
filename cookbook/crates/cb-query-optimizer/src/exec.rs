//! Stage 7, execution: Volcano iterators. Every operator is a `next()` that pulls rows from its children, so a
//! plan really runs and its results can be compared with the naive plan's.

use std::collections::{HashMap, VecDeque};

use crate::catalog::ColRef;
use crate::data::Db;
use crate::expr::{Expr, eval};
use crate::physical::{Op, Plan};
use crate::util::{NULL, Row, truthy};

trait RowIter {
    fn next(&mut self) -> Option<Row>;
}
type BoxIt<'a> = Box<dyn RowIter + 'a>;

struct SeqIt<'a> {
    rows: &'a [Row],
    i: usize,
}
impl RowIter for SeqIt<'_> {
    fn next(&mut self) -> Option<Row> {
        let r = self.rows.get(self.i)?.clone();
        self.i += 1;
        Some(r)
    }
}
struct IdxIt<'a> {
    rows: &'a [Row],
    ids: &'a [(i64, usize)],
    i: usize,
}
impl RowIter for IdxIt<'_> {
    fn next(&mut self) -> Option<Row> {
        let (_, id) = self.ids.get(self.i)?;
        self.i += 1;
        Some(self.rows[*id].clone())
    }
}
struct FilterIt<'a> {
    src: BoxIt<'a>,
    pred: Expr,
    schema: Vec<ColRef>,
}
impl RowIter for FilterIt<'_> {
    fn next(&mut self) -> Option<Row> {
        loop {
            let r = self.src.next()?;
            if truthy(eval(&self.pred, &r, &self.schema)) {
                return Some(r);
            }
        }
    }
}
struct ProjIt<'a> {
    src: BoxIt<'a>,
    pos: Vec<usize>,
}
impl RowIter for ProjIt<'_> {
    fn next(&mut self) -> Option<Row> {
        let r = self.src.next()?;
        Some(self.pos.iter().map(|&p| r[p]).collect())
    }
}
struct NljIt<'a> {
    left: BoxIt<'a>,
    right: Option<BoxIt<'a>>,
    inner: Vec<Row>,
    cur: Option<Row>,
    i: usize,
    pred: Option<Expr>,
    schema: Vec<ColRef>,
}
impl RowIter for NljIt<'_> {
    fn next(&mut self) -> Option<Row> {
        if let Some(mut r) = self.right.take() {
            while let Some(x) = r.next() {
                self.inner.push(x);
            }
        } // materialise inner once
        loop {
            if self.cur.is_none() {
                self.cur = Some(self.left.next()?);
                self.i = 0;
            }
            let l = self.cur.as_ref().unwrap();
            while self.i < self.inner.len() {
                let mut row = l.clone();
                row.extend_from_slice(&self.inner[self.i]);
                self.i += 1;
                if self
                    .pred
                    .as_ref()
                    .is_none_or(|p| truthy(eval(p, &row, &self.schema)))
                {
                    return Some(row);
                }
            }
            self.cur = None;
        }
    }
}
struct HashIt<'a> {
    probe: BoxIt<'a>,
    build: Option<BoxIt<'a>>,
    map: HashMap<i64, Vec<Row>>,
    lpos: usize,
    rpos: usize,
    queue: VecDeque<Row>,
    resid: Option<Expr>,
    schema: Vec<ColRef>,
}
impl RowIter for HashIt<'_> {
    fn next(&mut self) -> Option<Row> {
        if let Some(mut b) = self.build.take() {
            while let Some(r) = b.next() {
                if r[self.rpos] != NULL {
                    self.map.entry(r[self.rpos]).or_default().push(r);
                }
            }
        }
        loop {
            if let Some(r) = self.queue.pop_front() {
                return Some(r);
            }
            let p = self.probe.next()?;
            if let Some(ms) = self.map.get(&p[self.lpos]).filter(|_| p[self.lpos] != NULL) {
                for m in ms {
                    let mut row = p.clone();
                    row.extend_from_slice(m);
                    if self
                        .resid
                        .as_ref()
                        .is_none_or(|e| truthy(eval(e, &row, &self.schema)))
                    {
                        self.queue.push_back(row);
                    }
                }
            }
        }
    }
}
/// Blocking operators (Sort, MergeJoin here) do their work on the first `next()` and then stream the buffer.
struct Blocking<'a> {
    job: Option<Box<dyn FnOnce() -> Vec<Row> + 'a>>,
    out: std::vec::IntoIter<Row>,
}
impl RowIter for Blocking<'_> {
    fn next(&mut self) -> Option<Row> {
        if let Some(j) = self.job.take() {
            self.out = j().into_iter();
        }
        self.out.next()
    }
}
fn blocking<'a>(job: impl FnOnce() -> Vec<Row> + 'a) -> BoxIt<'a> {
    Box::new(Blocking {
        job: Some(Box::new(job)),
        out: Vec::new().into_iter(),
    })
}
fn drain(mut it: BoxIt<'_>) -> Vec<Row> {
    let mut v = Vec::new();
    while let Some(r) = it.next() {
        v.push(r);
    }
    v
}
fn pos(schema: &[ColRef], c: ColRef) -> usize {
    schema.iter().position(|s| *s == c).expect("key in schema")
}

fn merge_join(
    l: Vec<Row>,
    r: Vec<Row>,
    (lp, rp): (usize, usize),
    resid: &Option<Expr>,
    schema: &[ColRef],
) -> Vec<Row> {
    let (mut out, mut i, mut j) = (Vec::new(), 0, 0);
    while i < l.len() && j < r.len() {
        let (a, b) = (l[i][lp], r[j][rp]);
        if a == NULL {
            i += 1;
            continue;
        }
        if b == NULL {
            j += 1;
            continue;
        }
        match a.cmp(&b) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                let ie = i + l[i..].iter().take_while(|x| x[lp] == a).count();
                let je = j + r[j..].iter().take_while(|x| x[rp] == a).count();
                for x in &l[i..ie] {
                    for y in &r[j..je] {
                        let row: Row = x.iter().chain(y.iter()).copied().collect();
                        if resid.as_ref().is_none_or(|e| truthy(eval(e, &row, schema))) {
                            out.push(row);
                        }
                    }
                }
                (i, j) = (ie, je);
            }
        }
    }
    out
}

fn build_iter<'a>(p: &'a Plan, db: &'a Db) -> BoxIt<'a> {
    let kid = |i: usize| build_iter(&p.kids[i], db);
    match &p.op {
        Op::SeqScan(t) => Box::new(SeqIt {
            rows: &db.data[*t],
            i: 0,
        }),
        Op::IndexScan { t, c, lo, hi } => {
            let ix = &db.index[&(*t, *c)];
            let (a, b) = (
                ix.partition_point(|(k, _)| k < lo),
                ix.partition_point(|(k, _)| k <= hi),
            );
            Box::new(IdxIt {
                rows: &db.data[*t],
                ids: &ix[a..b.max(a)],
                i: 0,
            })
        }
        Op::Filter(e) => Box::new(FilterIt {
            src: kid(0),
            pred: e.clone(),
            schema: p.schema.clone(),
        }),
        Op::Project(cols) => Box::new(ProjIt {
            src: kid(0),
            pos: cols.iter().map(|c| pos(&p.kids[0].schema, *c)).collect(),
        }),
        Op::Nlj(pred) => Box::new(NljIt {
            left: kid(0),
            right: Some(kid(1)),
            inner: vec![],
            cur: None,
            i: 0,
            pred: pred.clone(),
            schema: p.schema.clone(),
        }),
        Op::HashJoin { lk, rk, resid } => Box::new(HashIt {
            probe: kid(0),
            build: Some(kid(1)),
            map: HashMap::new(),
            lpos: pos(&p.kids[0].schema, *lk),
            rpos: pos(&p.kids[1].schema, *rk),
            queue: VecDeque::new(),
            resid: resid.clone(),
            schema: p.schema.clone(),
        }),
        Op::MergeJoin { lk, rk, resid } => {
            let (l, r) = (kid(0), kid(1));
            let keys = (pos(&p.kids[0].schema, *lk), pos(&p.kids[1].schema, *rk));
            let (resid, schema) = (resid.clone(), p.schema.clone());
            blocking(move || merge_join(drain(l), drain(r), keys, &resid, &schema))
        }
        Op::Sort(k) => {
            let (src, at) = (kid(0), pos(&p.schema, *k));
            blocking(move || {
                let mut v = drain(src);
                v.sort_by_key(|r| r[at]);
                v
            })
        }
    }
}

/// Runs a physical plan and returns every row it produces.
pub fn run(p: &Plan, db: &Db) -> Vec<Row> {
    drain(build_iter(p, db))
}
pub(crate) fn sorted(mut v: Vec<Row>) -> Vec<Row> {
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{make_db, spec};
    use crate::expr::{BinOp, bin, col};
    use crate::physical::{join_candidates, seq_scan};

    #[test]
    fn every_join_algorithm_returns_the_same_rows() {
        let db = make_db(vec![
            spec(
                "l",
                &["k"],
                &[],
                vec![vec![1], vec![2], vec![2], vec![NULL]],
            ),
            spec(
                "r",
                &["k", "v"],
                &[],
                vec![vec![2, 20], vec![1, 10], vec![3, 30], vec![NULL, 0]],
            ),
        ]);
        let (l, r) = (seq_scan(&db.cat, 0), seq_scan(&db.cat, 1));
        let pred = [bin(BinOp::Eq, col(0, 0), col(1, 0))];
        let results: Vec<Vec<Row>> = join_candidates(&l, &r, &pred, 3.0)
            .iter()
            .map(|p| sorted(run(p, &db)))
            .collect();
        assert_eq!(results.len(), 3, "nested loop, hash join and merge join");
        let expect = vec![vec![1, 1, 10], vec![2, 2, 20], vec![2, 2, 20]];
        for r in &results {
            assert_eq!(r, &expect, "NULL never joins");
        }
    }
}
