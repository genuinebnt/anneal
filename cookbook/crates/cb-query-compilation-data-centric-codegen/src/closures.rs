//! Engine 3a, closure compilation with produce / consume. The plan becomes one tree of boxed closures: decisions
//! (which operator, which column) are made once, at compile time. What remains is an indirect call per closure per
//! tuple. `col <op> const` is fused into one closure (a "superinstruction") when `fuse` is on.

use std::cell::RefCell;
use std::rc::Rc;

use crate::plan::{
    BinOp, Db, Expr, FALSE, Plan, Query, TRUE, V, and3, apply, arith, f_add, f_mod, f_mul, f_sub,
    not3, or3, split, width,
};
use crate::runtime::{AggState, FlatTable, Stats, ind};

type ExprFn = Box<dyn Fn(&[V], &mut Stats) -> V>;
/// "Code that consumes one tuple": the tuple is already in the register file.
type Sink = Box<dyn FnMut(&mut [V], &mut Stats)>;
type Pipeline = Box<dyn FnMut(&mut [V], &mut Stats)>;
/// Given the register slots that hold the producer's output columns, build the consumer code.
type Consumer<'a> = Box<dyn FnOnce(&mut ClosureGen, &[usize]) -> Sink + 'a>;

struct ClosureGen {
    slots: usize,
    pipelines: Vec<Pipeline>, // in execution order: a build pipeline is pushed before the pipeline that probes it
    fuse: bool,
}
impl ClosureGen {
    fn alloc(&mut self, n: usize) -> Vec<usize> {
        let first = self.slots;
        self.slots += n;
        (first..self.slots).collect()
    }
}
fn bin_closure<const C: bool>(a: ExprFn, b: ExprFn, f: impl Fn(V, V) -> V + 'static) -> ExprFn {
    Box::new(move |r, s| {
        ind::<C>(s);
        let x = a(r, s);
        let y = b(r, s);
        f(x, y)
    })
}
fn col_const<const C: bool>(slot: usize, k: i64, f: impl Fn(i64, i64) -> V + 'static) -> ExprFn {
    Box::new(move |r, s| {
        ind::<C>(s);
        match r[slot] {
            Some(x) => f(x, k),
            None => None,
        }
    })
}
fn compile_expr<const C: bool>(e: &Expr, map: &[usize], fuse: bool) -> ExprFn {
    match e {
        Expr::Col(i) => {
            let slot = map[*i];
            Box::new(move |r, s| {
                ind::<C>(s);
                r[slot]
            })
        }
        Expr::Lit(v) => {
            let v = *v;
            Box::new(move |_, s| {
                ind::<C>(s);
                v
            })
        }
        Expr::Not(a) => {
            let a = compile_expr::<C>(a, map, fuse);
            Box::new(move |r, s| {
                ind::<C>(s);
                not3(a(r, s))
            })
        }
        Expr::IsNull(a) => {
            let a = compile_expr::<C>(a, map, fuse);
            Box::new(move |r, s| {
                ind::<C>(s);
                Some(a(r, s).is_none() as i64)
            })
        }
        Expr::Bin(op, l, r) => {
            if let (true, Expr::Col(i), Expr::Lit(Some(k))) = (fuse, &**l, &**r) {
                let (slot, k) = (map[*i], *k);
                match op {
                    BinOp::Lt => return col_const::<C>(slot, k, |x, y| Some((x < y) as i64)),
                    BinOp::Gt => return col_const::<C>(slot, k, |x, y| Some((x > y) as i64)),
                    BinOp::Le => return col_const::<C>(slot, k, |x, y| Some((x <= y) as i64)),
                    BinOp::Ge => return col_const::<C>(slot, k, |x, y| Some((x >= y) as i64)),
                    BinOp::Eq => return col_const::<C>(slot, k, |x, y| Some((x == y) as i64)),
                    BinOp::Ne => return col_const::<C>(slot, k, |x, y| Some((x != y) as i64)),
                    BinOp::Add => return col_const::<C>(slot, k, f_add),
                    BinOp::Sub => return col_const::<C>(slot, k, f_sub),
                    BinOp::Mul => return col_const::<C>(slot, k, f_mul),
                    BinOp::Mod => return col_const::<C>(slot, k, f_mod),
                    BinOp::And | BinOp::Or => {}
                }
            }
            let a = compile_expr::<C>(l, map, fuse);
            let b = compile_expr::<C>(r, map, fuse);
            // `match op` runs HERE, once. Each arm creates a closure type with the operator baked in.
            match op {
                BinOp::And => Box::new(move |r, s| {
                    ind::<C>(s);
                    let x = a(r, s);
                    if x == FALSE { FALSE } else { and3(x, b(r, s)) }
                }),
                BinOp::Or => Box::new(move |r, s| {
                    ind::<C>(s);
                    let x = a(r, s);
                    if x == TRUE { TRUE } else { or3(x, b(r, s)) }
                }),
                BinOp::Add => bin_closure::<C>(a, b, |x, y| arith(x, y, f_add)),
                BinOp::Sub => bin_closure::<C>(a, b, |x, y| arith(x, y, f_sub)),
                BinOp::Mul => bin_closure::<C>(a, b, |x, y| arith(x, y, f_mul)),
                BinOp::Mod => bin_closure::<C>(a, b, |x, y| arith(x, y, f_mod)),
                BinOp::Eq => bin_closure::<C>(a, b, |x, y| apply(BinOp::Eq, x, y)),
                BinOp::Ne => bin_closure::<C>(a, b, |x, y| apply(BinOp::Ne, x, y)),
                BinOp::Lt => bin_closure::<C>(a, b, |x, y| apply(BinOp::Lt, x, y)),
                BinOp::Le => bin_closure::<C>(a, b, |x, y| apply(BinOp::Le, x, y)),
                BinOp::Gt => bin_closure::<C>(a, b, |x, y| apply(BinOp::Gt, x, y)),
                BinOp::Ge => bin_closure::<C>(a, b, |x, y| apply(BinOp::Ge, x, y)),
            }
        }
    }
}
fn closure_produce<'a, const C: bool>(
    p: &'a Plan,
    db: &'a Db,
    g: &mut ClosureGen,
    consume: Consumer<'a>,
) {
    match p {
        Plan::Scan(t) => {
            let table = db[*t].clone();
            let slots = g.alloc(table.cols.len());
            let mut sink = consume(g, &slots);
            g.pipelines.push(Box::new(move |regs, s| {
                for i in 0..table.rows {
                    for (c, &slot) in table.cols.iter().zip(&slots) {
                        regs[slot] = c[i];
                    }
                    ind::<C>(s);
                    sink(regs, s);
                }
            }));
        }
        Plan::Filter(child, e) => closure_produce::<C>(
            child,
            db,
            g,
            Box::new(move |g, slots| {
                let preds: Vec<ExprFn> = split(e)
                    .iter()
                    .map(|c| compile_expr::<C>(c, slots, g.fuse))
                    .collect();
                let mut parent = consume(g, slots);
                Box::new(move |regs, s| {
                    for p in &preds {
                        if C {
                            s.pred_evals += 1;
                        }
                        if p(regs, s) != TRUE {
                            return; // "continue" of the scan loop
                        }
                    }
                    ind::<C>(s);
                    parent(regs, s);
                })
            }),
        ),
        Plan::Project(child, es) => closure_produce::<C>(
            child,
            db,
            g,
            Box::new(move |g, slots| {
                let fns: Vec<ExprFn> = es
                    .iter()
                    .map(|e| compile_expr::<C>(e, slots, g.fuse))
                    .collect();
                let out = g.alloc(es.len()); // fresh slots: an output may not clobber an input another output still reads
                let mut parent = consume(g, &out);
                Box::new(move |regs, s| {
                    for (f, &o) in fns.iter().zip(&out) {
                        regs[o] = f(regs, s);
                    }
                    ind::<C>(s);
                    parent(regs, s);
                })
            }),
        ),
        Plan::Join {
            build,
            probe,
            build_key,
            probe_key,
        } => {
            // flat row storage: key -> row numbers, row n lives at rows[n*w .. (n+1)*w]
            let table: Rc<RefCell<FlatTable>> = Rc::default();
            let build_width = width(build, db);
            let t2 = table.clone();
            let key_col = *build_key;
            closure_produce::<C>(
                build,
                db,
                g,
                Box::new(move |_, slots| {
                    let slots = slots.to_vec();
                    Box::new(move |regs, _| {
                        let Some(k) = regs[slots[key_col]] else {
                            return;
                        };
                        let (map, rows) = &mut *t2.borrow_mut();
                        map.entry(k)
                            .or_default()
                            .push((rows.len() / slots.len()) as u32);
                        rows.extend(slots.iter().map(|&i| regs[i]));
                    })
                }),
            ); // <- the build PIPELINE is complete and registered
            let probe_col = *probe_key;
            closure_produce::<C>(
                probe,
                db,
                g,
                Box::new(move |g, probe_slots| {
                    let key = probe_slots[probe_col];
                    let mine = g.alloc(build_width);
                    let mut all = probe_slots.to_vec();
                    all.extend(&mine);
                    let mut parent = consume(g, &all);
                    Box::new(move |regs, s| {
                        let Some(k) = regs[key] else { return };
                        let t = table.borrow();
                        let Some(matches) = t.0.get(&k) else { return };
                        for &m in matches {
                            let at = m as usize * build_width;
                            for (i, &slot) in mine.iter().enumerate() {
                                regs[slot] = t.1[at + i];
                            }
                            ind::<C>(s);
                            parent(regs, s);
                        }
                    })
                }),
            );
        }
    }
}
struct ClosureQuery {
    gen_: ClosureGen,
    agg: Option<Rc<RefCell<AggState>>>,
    out: Rc<RefCell<Vec<Vec<V>>>>,
}
fn closure_compile<const C: bool>(q: &Query, db: &Db, fuse: bool) -> ClosureQuery {
    let mut g = ClosureGen {
        slots: 0,
        pipelines: vec![],
        fuse,
    };
    let agg = q
        .agg
        .as_ref()
        .map(|a| Rc::new(RefCell::new(AggState::new(a))));
    let out: Rc<RefCell<Vec<Vec<V>>>> = Rc::default();
    let (agg2, out2) = (agg.clone(), out.clone());
    closure_produce::<C>(
        &q.plan,
        db,
        &mut g,
        Box::new(move |g, slots| {
            let slots = slots.to_vec();
            match (&q.agg, agg2) {
                (Some(a), Some(state)) => {
                    let keys: Vec<usize> = a.group.iter().map(|&k| slots[k]).collect();
                    let args: Vec<ExprFn> = a
                        .aggs
                        .iter()
                        .map(|(_, e)| compile_expr::<C>(e, &slots, g.fuse))
                        .collect();
                    let (mut kb, mut ab) = (vec![], vec![]);
                    Box::new(move |regs, s| {
                        kb.clear();
                        kb.extend(keys.iter().map(|&k| regs[k]));
                        ab.clear();
                        ab.extend(args.iter().map(|f| f(regs, s)));
                        state.borrow_mut().update(&kb, &ab);
                    })
                }
                _ => Box::new(move |regs, _| {
                    out2.borrow_mut()
                        .push(slots.iter().map(|&i| regs[i]).collect())
                }),
            }
        }),
    );
    ClosureQuery { gen_: g, agg, out }
}
pub(crate) fn run_closure<const C: bool>(
    q: &Query,
    db: &Db,
    fuse: bool,
    s: &mut Stats,
) -> Vec<Vec<V>> {
    let mut c = closure_compile::<C>(q, db, fuse);
    let mut regs = vec![None; c.gen_.slots];
    for p in &mut c.gen_.pipelines {
        ind::<C>(s);
        p(&mut regs, s);
    }
    c.gen_.pipelines.clear(); // drops the sinks and with them their Rc clones of the result state
    match c.agg {
        Some(a) => Rc::try_unwrap(a)
            .unwrap_or_else(|_| panic!("sole owner"))
            .into_inner()
            .finish(),
        None => Rc::try_unwrap(c.out)
            .unwrap_or_else(|_| panic!("sole owner"))
            .into_inner(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::filter_query;
    use crate::optimizer::{OPT, optimize};
    use crate::oracle::oracle;
    use crate::runtime::sorted;

    #[test]
    fn fusing_col_op_const_keeps_the_answer_and_removes_calls() {
        let (db, q) = filter_query(2000);
        let q = optimize(&q, &db, OPT);
        let (mut fused, mut unfused) = (Stats::default(), Stats::default());
        let a = sorted(run_closure::<true>(&q, &db, true, &mut fused));
        let b = sorted(run_closure::<true>(&q, &db, false, &mut unfused));
        assert_eq!(a, b);
        assert_eq!(a, oracle(&q, &db));
        assert!(
            fused.indirect < unfused.indirect,
            "a superinstruction is one closure, not three"
        );
        assert_eq!(
            fused.switch, 0,
            "compiled closures never dispatch on an expression node"
        );
    }
}
