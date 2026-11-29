//! The framework: the `Analysis` trait (lattice, join, bottom, boundary, transfer, direction), the worklist solver
//! with three orders, and the fixpoint and monotonicity checks every analysis must pass. The generator `Rng` lives
//! here because `Analysis::arbitrary` draws random facts from it.

use std::collections::{BTreeSet, VecDeque};

use crate::ir::{Cfg, Item, Term};

/// The xorshift generator the checks draw random programs, inputs and facts from.
pub struct Rng(u64);

impl Rng {
    /// A generator that starts from `seed` (any value but 0).
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }
    pub(crate) fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub(crate) fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
    pub(crate) fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

pub(crate) trait Analysis {
    type Fact: Clone + PartialEq + std::fmt::Debug;
    const FORWARD: bool;
    fn name(&self) -> &'static str;
    /// Identity of `join` (the "no information yet" value every block starts with).
    fn bottom(&self) -> Self::Fact;
    /// Fact at the flow entry (program entry when forward, every `ret` when backward).
    fn boundary(&self) -> Self::Fact;
    fn join(&self, a: &Self::Fact, b: &Self::Fact) -> Self::Fact;
    /// Transfer across ONE item (instruction or terminator) in the direction of the analysis.
    fn transfer(&self, it: Item<'_>, loc: (usize, usize), f: &Self::Fact) -> Self::Fact;
    fn arbitrary(&self, rng: &mut Rng) -> Self::Fact;
    fn show(&self, f: &Self::Fact) -> String;
}

fn leq<A: Analysis>(a: &A, x: &A::Fact, y: &A::Fact) -> bool {
    a.join(x, y) == *y
}

/// Facts at the `m + 1` program points of block `b` (point k = just before item k), given the fact at the flow entry.
pub(crate) fn points<A: Analysis>(a: &A, cfg: &Cfg, b: usize, entry: &A::Fact) -> Vec<A::Fact> {
    let m = cfg.items(b);
    let mut p = vec![entry.clone(); m + 1];
    if A::FORWARD {
        for k in 0..m {
            p[k + 1] = a.transfer(cfg.item(b, k), (b, k), &p[k]);
        }
    } else {
        for k in (0..m).rev() {
            p[k] = a.transfer(cfg.item(b, k), (b, k), &p[k + 1]);
        }
    }
    p
}
fn block_transfer<A: Analysis>(a: &A, cfg: &Cfg, b: usize, f: &A::Fact) -> A::Fact {
    let p = points(a, cfg, b, f);
    if A::FORWARD {
        p[cfg.items(b)].clone()
    } else {
        p[0].clone()
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Order {
    Fifo,
    Lifo,
    Rpo,
}
const ORDERS: [Order; 3] = [Order::Fifo, Order::Lifo, Order::Rpo];

struct Flow {
    preds: Vec<Vec<usize>>,
    succs: Vec<Vec<usize>>,
    entry: Vec<bool>,
    prio: Vec<usize>,
}
fn reverse_postorder(cfg: &Cfg) -> Vec<usize> {
    let n = cfg.n();
    let mut seen = vec![false; n];
    let mut post = vec![];
    for root in 0..n {
        if seen[root] {
            continue;
        }
        seen[root] = true;
        let mut stack = vec![(root, cfg.succs(root), 0usize)];
        while let Some((b, ss, i)) = stack.last_mut() {
            if *i < ss.len() {
                let s = ss[*i];
                *i += 1;
                if !seen[s] {
                    seen[s] = true;
                    stack.push((s, cfg.succs(s), 0));
                }
            } else {
                post.push(*b);
                stack.pop();
            }
        }
    }
    post.reverse();
    post
}
fn flow_for<A: Analysis>(cfg: &Cfg) -> Flow {
    let n = cfg.n();
    let preds = cfg.preds_all();
    let succs: Vec<Vec<usize>> = (0..n).map(|b| cfg.succs(b)).collect();
    let rpo = reverse_postorder(cfg);
    let mut prio = vec![0; n];
    for (i, &b) in rpo.iter().enumerate() {
        prio[b] = if A::FORWARD { i } else { n - 1 - i };
    }
    if A::FORWARD {
        let mut entry = vec![false; n];
        entry[0] = true;
        Flow {
            preds,
            succs,
            entry,
            prio,
        }
    } else {
        let entry = (0..n)
            .map(|b| matches!(cfg.blocks[b].term, Term::Ret(_)))
            .collect();
        Flow {
            preds: succs,
            succs: preds,
            entry,
            prio,
        }
    }
}
fn compute_in<A: Analysis>(a: &A, fl: &Flow, outs: &[A::Fact], b: usize) -> A::Fact {
    let mut acc = if fl.entry[b] {
        a.boundary()
    } else {
        a.bottom()
    };
    for &p in &fl.preds[b] {
        acc = a.join(&acc, &outs[p]);
    }
    acc
}

struct Worklist {
    order: Order,
    q: VecDeque<usize>,
    set: BTreeSet<(usize, usize)>,
    queued: Vec<bool>,
}

impl Worklist {
    fn push(&mut self, b: usize, prio: &[usize]) {
        if self.queued[b] {
            return;
        }
        self.queued[b] = true;
        match self.order {
            Order::Rpo => {
                self.set.insert((prio[b], b));
            }
            _ => self.q.push_back(b),
        }
    }
    fn pop(&mut self) -> Option<usize> {
        let b = match self.order {
            Order::Fifo => self.q.pop_front(),
            Order::Lifo => self.q.pop_back(),
            Order::Rpo => self.set.pop_first().map(|(_, b)| b),
        }?;
        self.queued[b] = false;
        Some(b)
    }
}

pub(crate) struct Solution<F> {
    pub(crate) ins: Vec<F>,  // fact at the flow entry of each block
    pub(crate) outs: Vec<F>, // fact at the flow exit
    evals: usize,            // block transfer evaluations (the cost measure)
}
pub(crate) fn solve<A: Analysis>(a: &A, cfg: &Cfg, order: Order) -> Solution<A::Fact> {
    let n = cfg.n();
    let fl = flow_for::<A>(cfg);
    let mut ins = vec![a.bottom(); n];
    let mut outs = vec![a.bottom(); n];
    let mut wl = Worklist {
        order,
        q: VecDeque::new(),
        set: BTreeSet::new(),
        queued: vec![false; n],
    };
    for b in 0..n {
        wl.push(b, &fl.prio);
    }
    let mut evals = 0;
    while let Some(b) = wl.pop() {
        let inn = compute_in(a, &fl, &outs, b);
        let out = block_transfer(a, cfg, b, &inn);
        evals += 1;
        ins[b] = inn;
        if out != outs[b] {
            outs[b] = out;
            for &s in &fl.succs[b] {
                wl.push(s, &fl.prio);
            }
        }
    }
    Solution { ins, outs, evals }
}

/// A solution is a fixpoint iff one more application of every equation changes nothing.
fn is_fixpoint<A: Analysis>(a: &A, cfg: &Cfg, s: &Solution<A::Fact>) -> bool {
    let fl = flow_for::<A>(cfg);
    (0..cfg.n()).all(|b| {
        s.ins[b] == compute_in(a, &fl, &s.outs, b)
            && s.outs[b] == block_transfer(a, cfg, b, &s.ins[b])
    })
}
fn check_monotone<A: Analysis>(a: &A, cfg: &Cfg, rng: &mut Rng) {
    for b in 0..cfg.n() {
        for k in 0..cfg.items(b) {
            for _ in 0..3 {
                let x = a.arbitrary(rng);
                let y = a.join(&x, &a.arbitrary(rng));
                assert!(leq(a, &x, &y));
                assert_eq!(
                    a.join(&x, &y),
                    a.join(&y, &x),
                    "{}: join not commutative",
                    a.name()
                );
                assert_eq!(a.join(&x, &x), x, "{}: join not idempotent", a.name());
                let (tx, ty) = (
                    a.transfer(cfg.item(b, k), (b, k), &x),
                    a.transfer(cfg.item(b, k), (b, k), &y),
                );
                assert!(
                    leq(a, &tx, &ty),
                    "{}: transfer not monotone at ({b},{k}): {x:?} <= {y:?} but {tx:?} !<= {ty:?}",
                    a.name()
                );
            }
        }
    }
}

/// Solve with all three orders, check they agree and form a fixpoint; return the RPO solution, the per-point facts
/// and the evaluation counts per order.
pub(crate) fn analyze<A: Analysis>(a: &A, cfg: &Cfg) -> (Vec<Vec<A::Fact>>, [usize; 3]) {
    let sols: Vec<Solution<A::Fact>> = ORDERS.iter().map(|o| solve(a, cfg, *o)).collect();
    for s in &sols[1..] {
        assert!(
            s.ins == sols[0].ins && s.outs == sols[0].outs,
            "{}: worklist orders disagree",
            a.name()
        );
    }
    assert!(
        is_fixpoint(a, cfg, &sols[2]),
        "{}: not a fixpoint",
        a.name()
    );
    let pf = (0..cfg.n())
        .map(|b| points(a, cfg, b, &sols[2].ins[b]))
        .collect();
    (pf, [sols[0].evals, sols[1].evals, sols[2].evals])
}

/// Object-safe wrapper so the monotonicity check can loop over analyses with different `Fact` types.
pub(crate) trait Monotone {
    fn monotone(&self, cfg: &Cfg, rng: &mut Rng);
}

impl<A: Analysis> Monotone for A {
    fn monotone(&self, cfg: &Cfg, rng: &mut Rng) {
        check_monotone(self, cfg, rng);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyses::{ConstProp, Liveness};
    use crate::parser::parse_cfg;

    const LOOP: &str = "
        b0: a = 1; jump b1
        b1: b = a + 1; br b b2 b3
        b2: a = b; jump b1
        b3: ret a
    ";

    #[test]
    fn reverse_postorder_puts_a_block_after_its_forward_predecessors() {
        assert_eq!(reverse_postorder(&parse_cfg(LOOP)), vec![0, 1, 3, 2]);
    }

    #[test]
    fn every_worklist_order_finds_the_same_fixpoint() {
        let cfg = parse_cfg(LOOP);
        let sols: Vec<_> = ORDERS.iter().map(|o| solve(&ConstProp, &cfg, *o)).collect();
        for s in &sols {
            assert_eq!(s.ins, sols[0].ins);
            assert!(is_fixpoint(&ConstProp, &cfg, s));
        }
    }

    #[test]
    fn a_backward_analysis_starts_at_every_ret() {
        let cfg = parse_cfg("b0: br a b1 b2\nb1: ret b\nb2: ret c");
        let live = Liveness {
            ignore_term_uses: false,
        };
        let s = solve(&live, &cfg, Order::Rpo);
        // block 0's facts flow out of its successors: b and c are both live, and `br a` reads a
        assert_eq!(s.outs[0], 0b111);
    }
}
