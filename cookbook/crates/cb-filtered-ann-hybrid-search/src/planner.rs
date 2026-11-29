//! The three plans (pre-filter, post-filter, in-filter) and the planner that picks one from a cost table calibrated per
//! predicate kind and selectivity bucket.

use crate::collection::{AttrIndex, Collection, Filter, random_filter};
use crate::graph::Graph;
use crate::{Rng, l2, recall};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Plan {
    Pre,
    Post,
    In,
}
pub(crate) struct Engine<'a> {
    pub(crate) c: &'a Collection,
    pub(crate) ix: AttrIndex,
    pub(crate) g: Graph,
}
pub(crate) const K: usize = 10;
impl<'a> Engine<'a> {
    pub(crate) fn pre(&self, q: &[f32], f: &Filter, k: usize) -> (Vec<usize>, u64) {
        let ids = self.ix.resolve(self.c, f);
        let mut v: Vec<(f32, usize)> = ids.iter().map(|&i| (l2(q, self.c.vec(i)), i)).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        (
            v.into_iter().take(k).map(|p| p.1).collect(),
            ids.len() as u64,
        )
    }
    fn post(&self, q: &[f32], f: &Filter, k: usize, sel: f64) -> (Vec<usize>, u64) {
        let ef = ((2.0 * k as f64 / sel.max(1e-9)).ceil() as usize).clamp(k, 400); // over-fetch ~2k/s, capped
        self.g.calls.set(0);
        let found = self.g.search_in(self.c, q, &|_| true, ef, &[self.g.entry]);
        let ids = found
            .into_iter()
            .map(|p| p.1)
            .filter(|&i| f.matches(&self.c.rows[i]))
            .take(k)
            .collect();
        (ids, self.g.calls.get())
    }
    pub(crate) fn infilter(&self, q: &[f32], f: &Filter, k: usize, ef: usize) -> (Vec<usize>, u64) {
        self.g.calls.set(0);
        let found = self.g.search_in(
            self.c,
            q,
            &|i| f.matches(&self.c.rows[i]),
            ef.max(k),
            &self.g.entries_for(f),
        );
        (
            found.into_iter().take(k).map(|p| p.1).collect(),
            self.g.calls.get(),
        )
    }
    pub(crate) fn run(&self, plan: Plan, q: &[f32], f: &Filter, sel: f64) -> (Vec<usize>, u64) {
        match plan {
            Plan::Pre => self.pre(q, f, K),
            Plan::Post => self.post(q, f, K, sel),
            Plan::In => self.infilter(q, f, K, 60),
        }
    }
}

// ---------- planner with a calibrated cost table ----------

pub(crate) const BUCKETS: usize = 11;
/// A graph plan must look RISK times cheaper than the exact scan to be chosen: its cost varies per query (and per bucket edge),
/// while pre-filter cost is known exactly. Asymmetric risk is why real planners prefer the exact path near the crossover.
const RISK: f64 = 1.25;
fn bucket(sel: f64) -> usize {
    ((-sel.max(1e-6).log2()).floor().max(0.0) as usize).min(BUCKETS - 1)
}

/// Stats are kept per (predicate kind, selectivity bucket): graph cost depends on HOW the matches are spread (a correlated
/// cluster filter is cheap with a medoid start node; an independent price range is not), which selectivity alone cannot see.
pub(crate) const KINDS: usize = 5;
pub(crate) const KIND_NAMES: [&str; KINDS] = [
    "cat=",
    "price in",
    "cluster in",
    "cat&price",
    "cluster&price",
];
fn kind(f: &Filter) -> usize {
    match f {
        Filter::CatEq(_) => 0,
        Filter::PriceRange(..) => 1,
        Filter::ClusterIn(_) => 2,
        Filter::And(a, _) => {
            if matches!(**a, Filter::CatEq(_)) {
                3
            } else {
                4
            }
        }
    }
}
pub(crate) fn slot(f: &Filter, sel: f64) -> usize {
    kind(f) * BUCKETS + bucket(sel)
}

#[derive(Default, Clone)]
pub(crate) struct Stat {
    pub(crate) n: usize,
    pub(crate) cost: f64,
    pub(crate) feasible: usize,
}
pub(crate) struct Planner {
    pub(crate) post: Vec<Stat>,
    pub(crate) inf: Vec<Stat>,
    pub(crate) pre: Vec<Stat>,
}

impl Planner {
    pub(crate) fn calibrate(e: &Engine, rng: &mut Rng, queries: usize) -> Self {
        let mut p = Planner {
            post: vec![Stat::default(); BUCKETS * KINDS],
            inf: vec![Stat::default(); BUCKETS * KINDS],
            pre: vec![Stat::default(); BUCKETS * KINDS],
        };
        for _ in 0..queries {
            let (f, q) = (random_filter(rng), e.c.query_vec(rng));
            let sel = e.ix.resolve(e.c, &f).len() as f64 / e.c.n() as f64; // exact count (real systems: bitmap popcount)
            let (truth, pre_cost) = e.pre(&q, &f, K);
            if truth.is_empty() {
                continue;
            }
            let b = slot(&f, sel);
            for (plan, table) in [(Plan::Post, &mut p.post), (Plan::In, &mut p.inf)] {
                let (got, cost) = e.run(plan, &q, &f, sel);
                let s = &mut table[b];
                s.n += 1;
                s.cost += cost as f64;
                s.feasible += (recall(&got, &truth) >= 0.8) as usize;
            }
            let s = &mut p.pre[b];
            s.n += 1;
            s.cost += pre_cost as f64;
            s.feasible += 1;
        }
        p
    }
    pub(crate) fn avg(s: &Stat) -> Option<f64> {
        (s.n > 0).then(|| s.cost / s.n as f64)
    }
    /// A graph plan is eligible in a bucket when calibration saw it reach recall >= 0.8 on >= 90% of queries there.
    pub(crate) fn eligible(&self, plan: Plan, slot: usize) -> bool {
        let t = match plan {
            Plan::Pre => return true,
            Plan::Post => &self.post,
            Plan::In => &self.inf,
        };
        let s = &t[slot];
        s.n >= 3 && s.feasible as f64 >= 0.9 * s.n as f64
    }
    pub(crate) fn choose(&self, slot: usize, est_matches: f64) -> Plan {
        let mut best = (est_matches, Plan::Pre); // pre-filter cost is known exactly from the index counts
        for (plan, t) in [(Plan::Post, &self.post), (Plan::In, &self.inf)] {
            let s = &t[slot];
            if self.eligible(plan, slot) {
                let c = s.cost / s.n as f64;
                if c * RISK < best.0 {
                    best = (c, plan);
                }
            }
        }
        best.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_are_powers_of_two_of_selectivity() {
        assert_eq!(bucket(1.0), 0);
        assert_eq!(bucket(0.5), 1);
        assert_eq!(bucket(0.3), 1);
        assert_eq!(bucket(0.25), 2);
        assert_eq!(
            bucket(1e-9),
            BUCKETS - 1,
            "tiny selectivities share the last bucket"
        );
    }

    #[test]
    fn with_no_reliable_graph_plan_the_planner_picks_pre_filter() {
        let empty = vec![Stat::default(); BUCKETS * KINDS];
        let p = Planner {
            post: empty.clone(),
            inf: empty.clone(),
            pre: empty,
        };
        assert_eq!(p.choose(0, 1e9), Plan::Pre);
    }
}
