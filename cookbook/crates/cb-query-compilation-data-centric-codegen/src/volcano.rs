//! Engine 1, the Volcano baseline: one `next()` call per tuple per operator, and the expression tree walked again for
//! every tuple.

use std::collections::HashMap;
use std::rc::Rc;

use crate::plan::{
    BinOp, Db, Expr, FALSE, Plan, Query, TRUE, Table, V, and3, apply, not3, or3, split,
};
use crate::runtime::{AggState, Stats, ind, sw};

fn interp<const C: bool>(e: &Expr, row: &[V], s: &mut Stats) -> V {
    sw::<C>(s);
    match e {
        Expr::Col(i) => row[*i],
        Expr::Lit(v) => *v,
        Expr::Bin(BinOp::And, a, b) => {
            let x = interp::<C>(a, row, s);
            if x == FALSE {
                FALSE
            } else {
                and3(x, interp::<C>(b, row, s))
            }
        }
        Expr::Bin(BinOp::Or, a, b) => {
            let x = interp::<C>(a, row, s);
            if x == TRUE {
                TRUE
            } else {
                or3(x, interp::<C>(b, row, s))
            }
        }
        Expr::Bin(op, a, b) => {
            let x = interp::<C>(a, row, s);
            let y = interp::<C>(b, row, s);
            apply(*op, x, y)
        }
        Expr::Not(a) => not3(interp::<C>(a, row, s)),
        Expr::IsNull(a) => Some(interp::<C>(a, row, s).is_none() as i64),
    }
}

trait Operator<const C: bool> {
    fn next(&mut self, s: &mut Stats) -> Option<Vec<V>>;
}
struct VScan {
    t: Rc<Table>,
    i: usize,
}
impl<const C: bool> Operator<C> for VScan {
    fn next(&mut self, _s: &mut Stats) -> Option<Vec<V>> {
        if self.i == self.t.rows {
            return None;
        }
        self.i += 1;
        Some(self.t.cols.iter().map(|c| c[self.i - 1]).collect())
    }
}
struct VFilter<const C: bool> {
    child: Box<dyn Operator<C>>,
    preds: Vec<Expr>,
}
impl<const C: bool> Operator<C> for VFilter<C> {
    fn next(&mut self, s: &mut Stats) -> Option<Vec<V>> {
        'rows: loop {
            ind::<C>(s);
            let row = self.child.next(s)?;
            for p in &self.preds {
                if C {
                    s.pred_evals += 1;
                }
                if interp::<C>(p, &row, s) != TRUE {
                    continue 'rows;
                }
            }
            return Some(row);
        }
    }
}
struct VProject<const C: bool> {
    child: Box<dyn Operator<C>>,
    exprs: Vec<Expr>,
}
impl<const C: bool> Operator<C> for VProject<C> {
    fn next(&mut self, s: &mut Stats) -> Option<Vec<V>> {
        ind::<C>(s);
        let row = self.child.next(s)?;
        Some(self.exprs.iter().map(|e| interp::<C>(e, &row, s)).collect())
    }
}
struct VJoin<const C: bool> {
    build: Box<dyn Operator<C>>,
    probe: Box<dyn Operator<C>>,
    build_key: usize,
    probe_key: usize,
    table: Option<HashMap<i64, Vec<Vec<V>>>>,
    current: Option<(Vec<V>, usize)>, // probe row, next match
}
impl<const C: bool> Operator<C> for VJoin<C> {
    fn next(&mut self, s: &mut Stats) -> Option<Vec<V>> {
        if self.table.is_none() {
            let mut m: HashMap<i64, Vec<Vec<V>>> = HashMap::new();
            loop {
                ind::<C>(s);
                let Some(r) = self.build.next(s) else { break };
                if let Some(k) = r[self.build_key] {
                    m.entry(k).or_default().push(r);
                }
            }
            self.table = Some(m);
        }
        loop {
            if let Some((pr, i)) = &mut self.current {
                let hit = pr[self.probe_key]
                    .and_then(|k| self.table.as_ref().unwrap().get(&k))
                    .and_then(|v| v.get(*i));
                if let Some(br) = hit {
                    *i += 1;
                    let mut out = pr.clone();
                    out.extend_from_slice(br);
                    return Some(out);
                }
            }
            ind::<C>(s);
            self.current = Some((self.probe.next(s)?, 0));
        }
    }
}
fn volcano_tree<const C: bool>(p: &Plan, db: &Db) -> Box<dyn Operator<C>> {
    match p {
        Plan::Scan(t) => Box::new(VScan {
            t: db[*t].clone(),
            i: 0,
        }),
        Plan::Filter(c, e) => Box::new(VFilter {
            child: volcano_tree::<C>(c, db),
            preds: split(e),
        }),
        Plan::Project(c, es) => Box::new(VProject {
            child: volcano_tree::<C>(c, db),
            exprs: es.clone(),
        }),
        Plan::Join {
            build,
            probe,
            build_key,
            probe_key,
        } => Box::new(VJoin {
            build: volcano_tree::<C>(build, db),
            probe: volcano_tree::<C>(probe, db),
            build_key: *build_key,
            probe_key: *probe_key,
            table: None,
            current: None,
        }),
    }
}
pub(crate) fn run_volcano<const C: bool>(q: &Query, db: &Db, s: &mut Stats) -> Vec<Vec<V>> {
    let mut root = volcano_tree::<C>(&q.plan, db);
    let mut out = vec![];
    let mut agg = q.agg.as_ref().map(AggState::new);
    loop {
        ind::<C>(s);
        let Some(row) = root.next(s) else { break };
        match (&mut agg, &q.agg) {
            (Some(st), Some(a)) => {
                let key: Vec<V> = a.group.iter().map(|&g| row[g]).collect();
                let args: Vec<V> = a
                    .aggs
                    .iter()
                    .map(|(_, e)| interp::<C>(e, &row, s))
                    .collect();
                st.update(&key, &args);
            }
            _ => out.push(row),
        }
    }
    agg.map_or(out, AggState::finish)
}
