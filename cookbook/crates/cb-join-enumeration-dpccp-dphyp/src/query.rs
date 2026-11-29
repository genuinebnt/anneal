//! The large-query form: relations with cardinalities and pairwise predicates with selectivities, dense enough for
//! 200 relations. The generator builds the five classic shapes: chain, cycle, star, clique and random.

use std::collections::HashSet;

use crate::graph::{Graph, HEdge};
use crate::util::Rng;

#[derive(Clone)]
pub(crate) struct Query {
    pub(crate) n: usize,
    pub(crate) card: Vec<f64>,
    pub(crate) pairs: Vec<(usize, usize, f64)>,
    pub(crate) sel: Vec<f64>, // dense n*n selectivity, 1.0 when no predicate
    pub(crate) has: Vec<bool>, // dense n*n edge presence
    pub(crate) adj: Vec<Vec<usize>>,
}

impl Query {
    fn new(n: usize, card: Vec<f64>, pairs: Vec<(usize, usize, f64)>) -> Query {
        let mut sel = vec![1.0; n * n];
        let mut has = vec![false; n * n];
        let mut adj = vec![Vec::new(); n];
        for &(a, b, s) in &pairs {
            sel[a * n + b] = s;
            sel[b * n + a] = s;
            has[a * n + b] = true;
            has[b * n + a] = true;
            adj[a].push(b);
            adj[b].push(a);
        }
        Query {
            n,
            card,
            pairs,
            sel,
            has,
            adj,
        }
    }

    /// Cardinality of joining exactly `members`: product of base cards times every predicate fully inside the set.
    pub(crate) fn card_of(&self, members: &[usize]) -> f64 {
        // summed in log space: 200 base cardinalities multiplied first would overflow f64 before the selectivities shrink it
        let mut inside = vec![false; self.n];
        let mut ln = 0.0;
        for &m in members {
            inside[m] = true;
            ln += self.card[m].ln();
        }
        for &(a, b, s) in &self.pairs {
            if inside[a] && inside[b] {
                ln += s.ln();
            }
        }
        ln.exp()
    }

    pub(crate) fn to_graph(&self) -> Graph {
        let edges = self
            .pairs
            .iter()
            .map(|&(a, b, s)| HEdge {
                u: 1 << a,
                v: 1 << b,
                sel: s,
            })
            .collect();
        Graph::new(self.card.clone(), edges)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Shape {
    Chain,
    Cycle,
    Star,
    Clique,
    Random,
}

pub(crate) const SHAPES: [Shape; 5] = [
    Shape::Chain,
    Shape::Cycle,
    Shape::Star,
    Shape::Clique,
    Shape::Random,
];

pub(crate) fn gen_query(rng: &mut Rng, shape: Shape, n: usize) -> Query {
    let card: Vec<f64> = (0..n)
        .map(|_| 10f64.powf(1.0 + 4.0 * rng.unit()).round())
        .collect();
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let mut raw: Vec<(usize, usize)> = Vec::new();
    let mut add = |a: usize, b: usize, raw: &mut Vec<(usize, usize)>| {
        let key = (a.min(b), a.max(b));
        if a != b && seen.insert(key) {
            raw.push(key);
        }
    };
    match shape {
        Shape::Chain => (1..n).for_each(|i| add(i - 1, i, &mut raw)),
        Shape::Cycle => {
            (1..n).for_each(|i| add(i - 1, i, &mut raw));
            if n >= 3 {
                add(n - 1, 0, &mut raw);
            }
        }
        Shape::Star => (1..n).for_each(|i| add(0, i, &mut raw)),
        Shape::Clique => (0..n).for_each(|i| (i + 1..n).for_each(|j| add(i, j, &mut raw))),
        Shape::Random => {
            // a random spanning tree keeps it connected, extra edges add cycles
            for k in 1..n {
                let p = rng.below(k as u64) as usize;
                add(p, k, &mut raw);
            }
            for _ in 0..n / 2 {
                let (a, b) = (rng.below(n as u64) as usize, rng.below(n as u64) as usize);
                add(a, b, &mut raw);
            }
        }
    }
    // selectivity ~ 1/max(|A|,|B|) (a foreign-key-like join) jittered by 0.3..3, never above 1
    let pairs = raw
        .into_iter()
        .map(|(a, b)| {
            let s = (1.0 / card[a].max(card[b])) * (0.3 + 2.7 * rng.unit());
            (a, b, s.min(1.0))
        })
        .collect();
    Query::new(n, card, pairs)
}
