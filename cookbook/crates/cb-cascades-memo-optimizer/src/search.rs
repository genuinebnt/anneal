//! The search: an explicit task stack with the Cascades tasks. OptimizeGroup picks the cheapest physical plan of a
//! (group, required order) under a limit; OptimizeInputs costs a candidate child by child and abandons it the moment
//! the cost so far exceeds the bound (branch-and-bound). Winners and failures are memoised per (group, order).

use std::collections::{HashMap, HashSet};

use crate::cost;
use crate::memo::{Entry, LOp, Memo, PExpr, POp, Winner};
use crate::plan::Plan;
use crate::query::{GroupId, INF, Query, Req};
use crate::rules::{RULES, Rule};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Task {
    OptimizeGroup { g: GroupId, req: Req, limit: f64 },
    Finalize { g: GroupId, req: Req, limit: f64 },
    ExploreGroup(GroupId),
    ExploreExpr(GroupId, usize),
    ApplyRule { g: GroupId, i: usize, rule: Rule },
}

/// OptimizeInputs is kept apart from `Task` because it carries a physical expression (not Copy)
#[derive(Clone, Debug)]
pub(crate) struct Inputs {
    g: GroupId,
    req: Req,
    pe: PExpr,
    local: f64,
    idx: usize,
    acc: f64,
    limit: f64,
}
enum Work {
    Basic(Task),
    OptimizeInputs(Inputs),
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Stats {
    pub(crate) tasks: usize,
    pub(crate) rule_fires: usize,
    candidates: usize,        // physical expressions considered
    pub(crate) costed: usize, // physical expressions whose inputs were all costed (not cut off)
    pub(crate) pruned: usize, // abandoned by branch-and-bound
    explored_exprs: usize,
}

pub(crate) struct Optimizer<'a> {
    pub(crate) memo: Memo<'a>,
    stack: Vec<Work>,
    prune: bool,
    best: HashMap<(GroupId, Req), Winner>, // cheapest complete candidate of each in-progress OptimizeGroup
    seen: HashSet<(GroupId, usize)>,
    pub(crate) applied: HashMap<(GroupId, usize, Rule), u32>,
    pub(crate) stats: Stats,
    root: GroupId,
}

impl<'a> Optimizer<'a> {
    /// initial logical plan: left-deep joins in a connected order, then one Select per filter stacked on top (so merge and pushdown have work to do)
    pub(crate) fn new(q: &'a Query, prune: bool) -> Optimizer<'a> {
        let memo = Memo {
            q,
            groups: vec![],
            by_key: HashMap::new(),
            by_expr: HashMap::new(),
            winners: HashMap::new(),
        };
        let mut o = Optimizer {
            memo,
            stack: vec![],
            prune,
            best: HashMap::new(),
            seen: HashSet::new(),
            applied: HashMap::new(),
            stats: Stats::default(),
            root: 0,
        };
        let order = q.connected_order();
        let mut g = o.memo.insert(LOp::Get(order[0])).0;
        for &t in &order[1..] {
            let leaf = o.memo.insert(LOp::Get(t)).0;
            g = o.memo.insert(LOp::Join(g, leaf)).0;
        }
        for i in 0..q.filters.len() {
            g = o.memo.insert(LOp::Select(1 << i, g)).0;
        }
        o.root = g;
        o
    }

    /// optimise the root for the query's required order and return the cheapest plan
    pub(crate) fn run(&mut self) -> Plan {
        let req = self.memo.q.order;
        self.stack.push(Work::Basic(Task::OptimizeGroup {
            g: self.root,
            req,
            limit: INF,
        }));
        while let Some(w) = self.stack.pop() {
            self.stats.tasks += 1;
            match w {
                Work::Basic(t) => self.basic(t),
                Work::OptimizeInputs(i) => self.optimize_inputs(i),
            }
        }
        self.extract(self.root, req)
    }

    pub(crate) fn push(&mut self, t: Task) {
        self.stack.push(Work::Basic(t));
    }

    fn basic(&mut self, t: Task) {
        match t {
            Task::OptimizeGroup { g, req, limit } => self.optimize_group(g, req, limit),
            Task::Finalize { g, req, limit } => {
                let entry = match self.best.remove(&(g, req)) {
                    Some(w) if w.cost <= limit => Entry::Won(w),
                    _ => Entry::Failed(limit),
                };
                self.memo.winners.insert((g, req), entry);
            }
            Task::ExploreGroup(g) => {
                if self.memo.groups[g].explored {
                    return;
                }
                self.memo.groups[g].explored = true; // expressions added later are scheduled by whoever adds them
                for i in (0..self.memo.groups[g].exprs.len()).rev() {
                    self.push(Task::ExploreExpr(g, i));
                }
            }
            Task::ExploreExpr(g, i) => {
                if !self.seen.insert((g, i)) {
                    return;
                }
                self.stats.explored_exprs += 1;
                let op = self.memo.groups[g].exprs[i];
                for rule in RULES {
                    if rule.matches(&op) {
                        self.push(Task::ApplyRule { g, i, rule }); // lowest promise first, so the highest is popped first
                    }
                }
                // inputs are explored BEFORE the rules run: patterns bind to the input groups' expressions, which must be complete
                match op {
                    LOp::Join(l, r) => {
                        self.push(Task::ExploreGroup(r));
                        self.push(Task::ExploreGroup(l));
                    }
                    LOp::Select(_, c) => self.push(Task::ExploreGroup(c)),
                    LOp::Get(_) => {}
                }
            }
            Task::ApplyRule { g, i, rule } => self.apply_rule(g, i, rule),
        }
    }

    // ----- OptimizeGroup: pick the cheapest physical plan of (g, req) under `limit`

    fn optimize_group(&mut self, g: GroupId, req: Req, limit: f64) {
        let limit = if self.prune { limit } else { INF };
        match self.memo.winners.get(&(g, req)) {
            Some(Entry::Won(_)) => return,
            Some(Entry::Failed(l)) if limit <= *l => return,
            _ => {}
        }
        if !self.memo.groups[g].explored {
            self.push(Task::OptimizeGroup { g, req, limit }); // run again after exploration
            self.push(Task::ExploreGroup(g));
            return;
        }
        self.best.remove(&(g, req));
        let mut cands = self.implementations(g, req);
        if let Some(col) = req {
            // ENFORCER: Sort(G, no requirement) competes with every plan that delivers the order natively
            let local = cost::sort(self.memo.groups[g].card);
            cands.push((
                0,
                PExpr {
                    op: POp::Sort { col },
                    kids: vec![(g, None)],
                },
                local,
            ));
        }
        cands.sort_by_key(|c| c.0);
        self.push(Task::Finalize { g, req, limit });
        self.stats.candidates += cands.len();
        for (_, pe, local) in cands {
            self.stack.push(Work::OptimizeInputs(Inputs {
                g,
                req,
                pe,
                local,
                idx: 0,
                acc: 0.0,
                limit,
            }));
        }
    }

    // ----- OptimizeInputs: cost a physical expression child by child with a bound

    fn optimize_inputs(&mut self, mut w: Inputs) {
        let cur = self.best.get(&(w.g, w.req)).map_or(INF, |b| b.cost);
        let bound = if self.prune { w.limit.min(cur) } else { INF };
        if w.local > bound {
            self.stats.pruned += 1;
            return;
        }
        for i in w.idx..w.pe.kids.len() {
            let (cg, creq) = w.pe.kids[i];
            match self.memo.winners.get(&(cg, creq)) {
                Some(Entry::Won(win)) => {
                    w.acc += win.cost;
                    if w.local + w.acc > bound {
                        self.stats.pruned += 1; // cost so far already exceeds the best known plan: BRANCH-AND-BOUND cut
                        return;
                    }
                }
                other => {
                    let climit = bound - w.local - w.acc;
                    if matches!(other, Some(Entry::Failed(l)) if climit <= *l) {
                        self.stats.pruned += 1; // the child already failed under an equal or larger limit
                        return;
                    }
                    w.idx = i;
                    self.stack.push(Work::OptimizeInputs(w));
                    self.push(Task::OptimizeGroup {
                        g: cg,
                        req: creq,
                        limit: climit,
                    });
                    return;
                }
            }
        }
        self.stats.costed += 1;
        let total = w.local + w.acc;
        if self.best.get(&(w.g, w.req)).is_none_or(|b| total < b.cost) {
            self.best.insert(
                (w.g, w.req),
                Winner {
                    cost: total,
                    pe: w.pe,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::close;

    #[test]
    fn pruning_saves_work_but_never_changes_the_optimum() {
        let q = Query::shaped(5, true, 100.0);
        let (mut with, mut without) = (Optimizer::new(&q, true), Optimizer::new(&q, false));
        let (a, b) = (with.run().cost, without.run().cost);
        assert!(close(a, b));
        assert!(with.stats.costed < without.stats.costed);
        assert!(with.stats.pruned > 0 && without.stats.pruned == 0);
    }

    #[test]
    fn every_rule_fires_at_most_once_per_expression() {
        let q = Query::shaped(4, true, 100.0);
        let mut o = Optimizer::new(&q, true);
        o.run();
        assert!(o.applied.values().all(|&c| c == 1));
        assert_eq!(o.stats.rule_fires, o.applied.len());
    }
}
