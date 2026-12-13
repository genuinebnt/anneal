//! Engine 2, vectorized: `next_batch` moves a batch of rows with a selection vector, so each operator and each
//! expression node dispatches once per BATCH, not once per row.

use std::collections::HashMap;
use std::rc::Rc;

use crate::plan::{
    BinOp, Db, Expr, Plan, Query, TRUE, Table, V, and3, apply, arith, f_add, f_mod, f_mul, f_sub,
    not3, or3, split, width,
};
use crate::runtime::{AggState, Stats, ind, sw};

struct Batch {
    cols: Vec<Vec<V>>,
    len: usize,
}
/// Evaluate one expression node for all selected rows at once: ONE dispatch, then a tight loop.
/// AND / OR evaluate both sides here (no per-row branch); the FILTER short-circuits by shrinking the selection vector.
fn eval_vec<const C: bool>(e: &Expr, b: &Batch, sel: &[u32], s: &mut Stats) -> Vec<V> {
    sw::<C>(s);
    macro_rules! zip {
        ($x:expr, $y:expr, $f:expr) => {
            $x.iter().zip(&$y).map(|(&a, &c)| $f(a, c)).collect()
        };
    }
    match e {
        Expr::Col(i) => {
            let c = &b.cols[*i];
            sel.iter().map(|&r| c[r as usize]).collect()
        }
        Expr::Lit(v) => vec![*v; sel.len()],
        Expr::Not(a) => eval_vec::<C>(a, b, sel, s).into_iter().map(not3).collect(),
        Expr::IsNull(a) => eval_vec::<C>(a, b, sel, s)
            .into_iter()
            .map(|v| Some(v.is_none() as i64))
            .collect(),
        Expr::Bin(op, l, r) => {
            let x = eval_vec::<C>(l, b, sel, s);
            let y = eval_vec::<C>(r, b, sel, s);
            // the `match op` sits OUTSIDE the loops: each arm is its own monomorphised kernel
            match op {
                BinOp::Add => zip!(x, y, |a, c| arith(a, c, f_add)),
                BinOp::Sub => zip!(x, y, |a, c| arith(a, c, f_sub)),
                BinOp::Mul => zip!(x, y, |a, c| arith(a, c, f_mul)),
                BinOp::Mod => zip!(x, y, |a, c| arith(a, c, f_mod)),
                BinOp::Eq => zip!(x, y, |a, c| apply(BinOp::Eq, a, c)),
                BinOp::Ne => zip!(x, y, |a, c| apply(BinOp::Ne, a, c)),
                BinOp::Lt => zip!(x, y, |a, c| apply(BinOp::Lt, a, c)),
                BinOp::Le => zip!(x, y, |a, c| apply(BinOp::Le, a, c)),
                BinOp::Gt => zip!(x, y, |a, c| apply(BinOp::Gt, a, c)),
                BinOp::Ge => zip!(x, y, |a, c| apply(BinOp::Ge, a, c)),
                BinOp::And => zip!(x, y, and3),
                BinOp::Or => zip!(x, y, or3),
            }
        }
    }
}
trait VecOp<const C: bool> {
    /// A returned batch may be empty; `None` is end of stream.
    fn next_batch(&mut self, s: &mut Stats) -> Option<Batch>;
}
struct BScan {
    t: Rc<Table>,
    i: usize,
    size: usize,
}
impl<const C: bool> VecOp<C> for BScan {
    fn next_batch(&mut self, _s: &mut Stats) -> Option<Batch> {
        if self.i == self.t.rows {
            return None;
        }
        let end = (self.i + self.size).min(self.t.rows);
        let b = Batch {
            cols: self
                .t
                .cols
                .iter()
                .map(|c| c[self.i..end].to_vec())
                .collect(),
            len: end - self.i,
        };
        self.i = end;
        Some(b)
    }
}
struct BFilter<const C: bool> {
    child: Box<dyn VecOp<C>>,
    preds: Vec<Expr>,
}
impl<const C: bool> VecOp<C> for BFilter<C> {
    fn next_batch(&mut self, s: &mut Stats) -> Option<Batch> {
        ind::<C>(s);
        let b = self.child.next_batch(s)?;
        let mut sel: Vec<u32> = (0..b.len as u32).collect(); // SELECTION VECTOR
        for p in &self.preds {
            if sel.is_empty() {
                break;
            }
            if C {
                s.pred_evals += sel.len() as u64;
            }
            let v = eval_vec::<C>(p, &b, &sel, s);
            let mut k = 0;
            for i in 0..sel.len() {
                if v[i] == TRUE {
                    sel[k] = sel[i];
                    k += 1;
                }
            }
            sel.truncate(k);
        }
        Some(Batch {
            cols: b
                .cols
                .iter()
                .map(|c| sel.iter().map(|&r| c[r as usize]).collect())
                .collect(),
            len: sel.len(),
        })
    }
}
struct BProject<const C: bool> {
    child: Box<dyn VecOp<C>>,
    exprs: Vec<Expr>,
}
impl<const C: bool> VecOp<C> for BProject<C> {
    fn next_batch(&mut self, s: &mut Stats) -> Option<Batch> {
        ind::<C>(s);
        let b = self.child.next_batch(s)?;
        let sel: Vec<u32> = (0..b.len as u32).collect();
        Some(Batch {
            cols: self
                .exprs
                .iter()
                .map(|e| eval_vec::<C>(e, &b, &sel, s))
                .collect(),
            len: b.len,
        })
    }
}
struct BuildSide {
    cols: Vec<Vec<V>>,
    map: HashMap<i64, Vec<u32>>,
}
struct BJoin<const C: bool> {
    build: Box<dyn VecOp<C>>,
    probe: Box<dyn VecOp<C>>,
    build_key: usize,
    probe_key: usize,
    build_width: usize,
    side: Option<BuildSide>,
}
impl<const C: bool> VecOp<C> for BJoin<C> {
    fn next_batch(&mut self, s: &mut Stats) -> Option<Batch> {
        if self.side.is_none() {
            let mut side = BuildSide {
                cols: vec![vec![]; self.build_width],
                map: HashMap::new(),
            };
            let mut n = 0u32;
            loop {
                ind::<C>(s);
                let Some(b) = self.build.next_batch(s) else {
                    break;
                };
                for r in 0..b.len {
                    if let Some(k) = b.cols[self.build_key][r] {
                        side.map.entry(k).or_default().push(n);
                        for (dst, src) in side.cols.iter_mut().zip(&b.cols) {
                            dst.push(src[r]);
                        }
                        n += 1;
                    }
                }
            }
            self.side = Some(side);
        }
        ind::<C>(s);
        let p = self.probe.next_batch(s)?;
        let side = self.side.as_ref().unwrap();
        let (mut pi, mut bi) = (vec![], vec![]); // matching row pairs, then gather column by column
        for r in 0..p.len {
            if let Some(m) = p.cols[self.probe_key][r].and_then(|k| side.map.get(&k)) {
                for &x in m {
                    pi.push(r);
                    bi.push(x as usize);
                }
            }
        }
        let mut cols: Vec<Vec<V>> = p
            .cols
            .iter()
            .map(|c| pi.iter().map(|&r| c[r]).collect())
            .collect();
        cols.extend(
            side.cols
                .iter()
                .map(|c| bi.iter().map(|&r| c[r]).collect::<Vec<V>>()),
        );
        Some(Batch {
            cols,
            len: pi.len(),
        })
    }
}
fn vector_tree<const C: bool>(p: &Plan, db: &Db, size: usize) -> Box<dyn VecOp<C>> {
    match p {
        Plan::Scan(t) => Box::new(BScan {
            t: db[*t].clone(),
            i: 0,
            size,
        }),
        Plan::Filter(c, e) => Box::new(BFilter {
            child: vector_tree::<C>(c, db, size),
            preds: split(e),
        }),
        Plan::Project(c, es) => Box::new(BProject {
            child: vector_tree::<C>(c, db, size),
            exprs: es.clone(),
        }),
        Plan::Join {
            build,
            probe,
            build_key,
            probe_key,
        } => Box::new(BJoin {
            build_width: width(build, db),
            build: vector_tree::<C>(build, db, size),
            probe: vector_tree::<C>(probe, db, size),
            build_key: *build_key,
            probe_key: *probe_key,
            side: None,
        }),
    }
}
pub(crate) fn run_vectorized<const C: bool>(
    q: &Query,
    db: &Db,
    size: usize,
    s: &mut Stats,
) -> Vec<Vec<V>> {
    let mut root = vector_tree::<C>(&q.plan, db, size);
    let mut out = vec![];
    let mut agg = q.agg.as_ref().map(AggState::new);
    let (mut key, mut args) = (vec![], vec![]);
    loop {
        ind::<C>(s);
        let Some(b) = root.next_batch(s) else { break };
        match (&mut agg, &q.agg) {
            (Some(st), Some(a)) => {
                let sel: Vec<u32> = (0..b.len as u32).collect();
                let arg_cols: Vec<Vec<V>> = a
                    .aggs
                    .iter()
                    .map(|(_, e)| eval_vec::<C>(e, &b, &sel, s))
                    .collect();
                for r in 0..b.len {
                    key.clear();
                    key.extend(a.group.iter().map(|&g| b.cols[g][r]));
                    args.clear();
                    args.extend(arg_cols.iter().map(|c| c[r]));
                    st.update(&key, &args);
                }
            }
            _ => out.extend((0..b.len).map(|r| b.cols.iter().map(|c| c[r]).collect::<Vec<V>>())),
        }
    }
    agg.map_or(out, AggState::finish)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::gen_case;
    use crate::oracle::oracle;
    use crate::runtime::sorted;

    #[test]
    fn every_batch_size_gives_the_oracle_answer() {
        for seed in 1..=60 {
            let (db, q) = gen_case(seed);
            let want = oracle(&q, &db);
            for size in [1, 2, 7, 1024] {
                let got = run_vectorized::<false>(&q, &db, size, &mut Stats::default());
                assert_eq!(sorted(got), want, "seed {seed}, batch {size}");
            }
        }
    }
}
