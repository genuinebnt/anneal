//! The abstract interpreter, generic over the domain. It walks the structured program, refines variables at each
//! guard, and runs each loop to a fixpoint with widening (after a delay), then a few narrowing passes. Alarms are
//! collected only on the final, stable invariant. A fuse gives up on a loop after [`MAX_ITERS`] steps and stays sound.

use std::collections::{HashMap, HashSet};

use crate::domains::Dom;

use crate::lang::{
    Chk, Cond, Expr, NV, OUT_LEN, Op, Prog, Stmt, TABLE_LEN, all_checks, collect_consts,
};

type Env<D> = Option<Vec<D>>;
#[derive(Clone)]
pub(crate) struct Config {
    thresholds: Vec<i64>,
    narrow: usize,
    widen: bool,
    delay: usize,
}
const MAX_ITERS: usize = 200;

pub(crate) struct An<D: Dom> {
    cfg: Config,
    rec: bool,
    pub(crate) alarms: HashSet<(usize, Chk)>,
    pub(crate) vals: HashMap<usize, D>,
    pub(crate) iters: usize,
    pub(crate) fuse_trips: usize,
}
fn join_env<D: Dom>(a: &Env<D>, b: &Env<D>) -> Env<D> {
    match (a, b) {
        (None, x) | (x, None) => x.clone(),
        (Some(x), Some(y)) => Some(x.iter().zip(y).map(|(p, q)| p.join(q)).collect()),
    }
}
fn widen_env<D: Dom>(a: &Env<D>, b: &Env<D>, th: &[i64]) -> Env<D> {
    match (a, b) {
        (None, x) | (x, None) => x.clone(),
        (Some(x), Some(y)) => Some(x.iter().zip(y).map(|(p, q)| p.widen(q, th)).collect()),
    }
}
fn meet_env<D: Dom>(a: &Env<D>, b: &Env<D>) -> Env<D> {
    let (Some(x), Some(y)) = (a, b) else {
        return None;
    };
    let v: Vec<D> = x.iter().zip(y).map(|(p, q)| p.meet(q)).collect();
    if v.iter().any(D::is_bot) {
        None
    } else {
        Some(v)
    }
}
fn leq_env<D: Dom>(a: &Env<D>, b: &Env<D>) -> bool {
    match (a, b) {
        (None, _) => true,
        (_, None) => false,
        (Some(x), Some(y)) => x.iter().zip(y).all(|(p, q)| p.leq(q)),
    }
}

impl<D: Dom> An<D> {
    fn new(cfg: Config) -> Self {
        An {
            cfg,
            rec: true,
            alarms: HashSet::new(),
            vals: HashMap::new(),
            iters: 0,
            fuse_trips: 0,
        }
    }
    fn alarm(&mut self, s: usize, c: Chk) {
        if self.rec {
            self.alarms.insert((s, c));
        }
    }
    fn record(&mut self, s: usize, v: &D) {
        if self.rec {
            let e = self.vals.entry(s).or_insert_with(D::bot);
            *e = e.join(v);
        }
    }
    fn eval(&mut self, e: &Expr, env: &[D]) -> D {
        match e {
            Expr::Num(k) => D::constant(*k),
            Expr::Var(v) => env[*v].clone(),
            Expr::Bin(s, op, l, r) => {
                let (a, b) = (self.eval(l, env), self.eval(r, env));
                if a.is_bot() || b.is_bot() {
                    return D::bot();
                }
                if *op == Op::Div && !b.excludes_zero() {
                    self.alarm(*s, Chk::Div);
                }
                let (res, ovf) = D::binop(*op, &a, &b);
                if ovf {
                    self.alarm(*s, Chk::Ovf);
                }
                self.record(*s, &res);
                res
            }
        }
    }
    fn index_ok(&mut self, site: usize, idx: &D, len: i64) {
        match idx.bounds() {
            Some((lo, hi)) if lo >= 0 && hi < len => {}
            Some(_) => self.alarm(site, Chk::Oob),
            None => {}
        }
    }
    fn assume(&mut self, c: &Cond, env: &[D], positive: bool) -> Env<D> {
        let op = if positive { c.op } else { c.op.negate() };
        let (a, b) = (self.eval(&c.l, env), self.eval(&c.r, env));
        if a.is_bot() || b.is_bot() {
            return None;
        }
        let (a2, b2) = D::assume(op, &a, &b);
        if a2.is_bot() || b2.is_bot() {
            return None;
        }
        let mut out = env.to_vec();
        for (e, refined) in [(&c.l, a2), (&c.r, b2)] {
            if let Expr::Var(i) = e {
                out[*i] = out[*i].meet(&refined);
                if out[*i].is_bot() {
                    return None;
                }
            }
        }
        Some(out)
    }
    fn exec(&mut self, stmts: &[Stmt], mut env: Env<D>) -> Env<D> {
        for s in stmts {
            let e = env.clone()?;
            env = match s {
                Stmt::Assign(site, v, ex) => {
                    let x = self.eval(ex, &e);
                    if x.is_bot() {
                        None
                    } else {
                        self.record(*site, &x);
                        let mut n = e;
                        n[*v] = x;
                        Some(n)
                    }
                }
                Stmt::Load(site, v, ex) => {
                    let i = self.eval(ex, &e);
                    if i.is_bot() {
                        None
                    } else {
                        self.index_ok(*site, &i, TABLE_LEN);
                        let x = D::range(0, 9).join(&D::constant(0)); // table entries are in [0,9]; an OOB read yields 0
                        self.record(*site, &x);
                        let mut n = e;
                        n[*v] = x;
                        Some(n)
                    }
                }
                Stmt::Store(site, i, v) => {
                    let (i, x) = (self.eval(i, &e), self.eval(v, &e));
                    if i.is_bot() || x.is_bot() {
                        None
                    } else {
                        self.index_ok(*site, &i, OUT_LEN);
                        Some(e)
                    }
                }
                Stmt::If(c, t, f) => {
                    let (et, ef) = (self.assume(c, &e, true), self.assume(c, &e, false));
                    let (rt, rf) = (self.exec(t, et), self.exec(f, ef));
                    join_env(&rt, &rf)
                }
                Stmt::While(c, body) => self.exec_while(c, body, e),
            };
        }
        env
    }
    fn exec_while(&mut self, c: &Cond, body: &[Stmt], init: Vec<D>) -> Env<D> {
        let saved = self.rec;
        self.rec = false; // alarms are only collected on the final, stable invariant
        let init = Some(init);
        let mut inv = init.clone();
        let mut it = 0;
        loop {
            let entry = self.assume_opt(c, &inv, true);
            let after = self.exec(body, entry);
            let cand = join_env(&init, &after);
            let next = if self.cfg.widen && it >= self.cfg.delay {
                widen_env(&inv, &cand, &self.cfg.thresholds)
            } else {
                join_env(&inv, &cand)
            };
            if leq_env(&next, &inv) {
                break;
            }
            inv = next;
            it += 1;
            self.iters += 1;
            if it > MAX_ITERS {
                // fuse: give up precision, stay sound
                self.fuse_trips += 1;
                inv = Some(vec![D::top(); NV]);
                break;
            }
        }
        for _ in 0..self.cfg.narrow {
            let entry = self.assume_opt(c, &inv, true);
            let after = self.exec(body, entry);
            inv = meet_env(&inv, &join_env(&init, &after));
            self.iters += 1;
        }
        self.rec = saved;
        let entry = self.assume_opt(c, &inv, true);
        if saved {
            let _ = self.exec(body, entry); // one recording pass over the stable invariant
        }
        self.assume_opt(c, &inv, false)
    }
    fn assume_opt(&mut self, c: &Cond, e: &Env<D>, pos: bool) -> Env<D> {
        e.as_ref().and_then(|v| self.assume(c, v, pos))
    }
}

pub(crate) fn analyze<D: Dom>(p: &Prog, cfg: &Config) -> (An<D>, Env<D>) {
    let mut an = An::<D>::new(cfg.clone());
    let init: Vec<D> = (0..NV)
        .map(|i| {
            if i < 2 {
                D::range(p.ranges[i].0, p.ranges[i].1)
            } else {
                D::constant(0)
            }
        })
        .collect();
    let out = an.exec(&p.stmts, Some(init));
    (an, out)
}
pub(crate) fn make_config(p: &Prog, thresholds: bool, narrow: usize, widen: bool) -> Config {
    let mut c = HashSet::new();
    collect_consts(&p.stmts, &mut c);
    c.extend([-1, 0, 1]);
    let mut th: Vec<i64> = if thresholds {
        c.into_iter().collect()
    } else {
        vec![]
    };
    th.sort();
    Config {
        thresholds: th,
        narrow,
        widen,
        delay: 1,
    }
}
/// (proven safe, total) checks.
pub(crate) fn precision(p: &Prog, alarms: &HashSet<(usize, Chk)>) -> (usize, usize) {
    let mut all = vec![];
    all_checks(&p.stmts, &mut all);
    (
        all.iter().filter(|c| !alarms.contains(c)).count(),
        all.len(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domains::Itv;
    use crate::lang::{B, Cmp, cond, num, var};

    #[test]
    fn a_guard_that_cannot_hold_makes_its_branch_unreachable() {
        // v0 in [0,5]; if (v0 < 0) { v2 = 100 / 0 } else { v2 = 1 }
        let mut b = B::default();
        let div = b.bin(Op::Div, num(100), num(0));
        let then = vec![b.assign(2, div)];
        let other = vec![b.assign(2, num(1))];
        let p = Prog::new(
            vec![Stmt::If(cond(Cmp::Lt, var(0), num(0)), then, other)],
            [(0, 5), (0, 0)],
        );
        let (an, out) = analyze::<Itv>(&p, &make_config(&p, true, 0, true));
        assert!(
            an.alarms.is_empty(),
            "the division is dead code: {:?}",
            an.alarms
        );
        assert_eq!(out.unwrap()[2], Itv::R(1, 1));
    }

    #[test]
    fn an_off_by_one_store_raises_a_bounds_alarm() {
        // i = 0; while (i <= 8) { out[i] = 0; i = i + 1 }
        let mut b = B::default();
        let init = b.assign(2, num(0));
        let st = b.store(var(2), num(0));
        let inc = b.bin(Op::Add, var(2), num(1));
        let step = b.assign(2, inc);
        let p = Prog::new(
            vec![
                init,
                Stmt::While(cond(Cmp::Le, var(2), num(8)), vec![st, step]),
            ],
            [(0, 0), (0, 0)],
        );
        let (an, _) = analyze::<Itv>(&p, &make_config(&p, true, 2, true));
        assert!(an.alarms.iter().any(|(_, c)| *c == Chk::Oob));
        assert_eq!(
            precision(&p, &an.alarms),
            (1, 2),
            "the increment is proved, the store is not"
        );
    }
}
