//! The small-query form, for exact search: a hypergraph over bitmask sets (n up to about 20), the cardinality of every
//! subset precomputed, and the DP table every bottom-up algorithm fills. Also the plan printer and a generator of
//! random hypergraphs.

use crate::util::{INF, Rng, bits};

#[derive(Clone, Copy, Debug)]
pub(crate) struct HEdge {
    pub(crate) u: u32,
    pub(crate) v: u32,
    pub(crate) sel: f64,
}

pub(crate) struct Graph {
    pub(crate) n: usize,
    pub(crate) edges: Vec<HEdge>,
    adj: Vec<u32>,                // neighbours through SIMPLE edges only
    pub(crate) simple: bool,      // every edge joins two single relations
    pub(crate) card_of: Vec<f64>, // cardinality of the join result of every subset
}

impl Graph {
    pub(crate) fn new(card: Vec<f64>, edges: Vec<HEdge>) -> Graph {
        let n = card.len();
        let mut adj = vec![0u32; n];
        let mut simple = true;
        for e in &edges {
            if e.u.count_ones() == 1 && e.v.count_ones() == 1 {
                adj[e.u.trailing_zeros() as usize] |= e.v;
                adj[e.v.trailing_zeros() as usize] |= e.u;
            } else {
                simple = false;
            }
        }
        // card(S) = product of base cards * every edge fully inside S: a pure function of the SET, so the same
        // for every join order (this is what makes the DP's principle of optimality valid).
        let mut card_of = vec![1.0; 1 << n];
        for s in 1..(1u32 << n) {
            let mut c: f64 = bits(s).map(|i| card[i as usize]).product();
            for e in &edges {
                if (e.u | e.v) & !s == 0 {
                    c *= e.sel;
                }
            }
            card_of[s as usize] = c;
        }
        Graph {
            n,
            edges,
            adj,
            simple,
            card_of,
        }
    }

    pub(crate) fn full(&self) -> u32 {
        ((1u64 << self.n) - 1) as u32
    }

    /// Simple-edge neighbourhood of a set (excluding the set).
    pub(crate) fn neigh(&self, s: u32) -> u32 {
        bits(s).fold(0, |acc, i| acc | self.adj[i as usize]) & !s
    }

    /// Is there a hyperedge with one end inside `a` and the other inside `b`?
    pub(crate) fn edge_between(&self, a: u32, b: u32) -> bool {
        if self.simple {
            return self.neigh(a) & b != 0;
        }
        self.edges
            .iter()
            .any(|e| (e.u & a == e.u && e.v & b == e.v) || (e.v & a == e.v && e.u & b == e.u))
    }

    /// Connectivity of the sub-graph induced on `s` (simple edges only).
    pub(crate) fn connected(&self, s: u32) -> bool {
        let mut reach = s.isolate_lowest_one();
        loop {
            let next = reach | (self.neigh(reach) & s);
            if next == reach {
                return reach == s;
            }
            reach = next;
        }
    }
}

/// DP table: best cost per connected subset + the split that achieved it + instrumentation.
pub(crate) struct Dp {
    pub(crate) cost: Vec<f64>,
    split: Vec<u32>,
    pub(crate) pairs: u64, // valid (connected, adjacent, disjoint) pairs handed to the cost function
    pub(crate) checks: u64, // candidate pairs examined, valid or not
}

impl Dp {
    pub(crate) fn new(g: &Graph) -> Dp {
        let mut cost = vec![INF; 1 << g.n];
        for i in 0..g.n {
            cost[1 << i] = 0.0;
        }
        Dp {
            cost,
            split: vec![0; 1 << g.n],
            pairs: 0,
            checks: 0,
        }
    }

    /// Cost the join S1 x S2. The asserts prove that the enumeration order always has both inputs solved already.
    pub(crate) fn relax(&mut self, g: &Graph, a: u32, b: u32) {
        assert!(
            self.cost[a as usize].is_finite() && self.cost[b as usize].is_finite(),
            "input plan not ready"
        );
        self.pairs += 1;
        let s = (a | b) as usize;
        let c = self.cost[a as usize] + self.cost[b as usize] + g.card_of[s];
        if c < self.cost[s] {
            self.cost[s] = c;
            self.split[s] = a;
        }
    }

    pub(crate) fn best(&self, g: &Graph) -> f64 {
        self.cost[g.full() as usize]
    }
}

pub(crate) fn explain(g: &Graph, dp: &Dp, s: u32, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth);
    if s.count_ones() == 1 {
        out.push_str(&format!(
            "{pad}Scan R{} (rows={:.0})\n",
            s.trailing_zeros(),
            g.card_of[s as usize]
        ));
        return;
    }
    let a = dp.split[s as usize];
    out.push_str(&format!(
        "{pad}Join (rows={:.1}, cost={:.1})\n",
        g.card_of[s as usize], dp.cost[s as usize]
    ));
    explain(g, dp, a, depth + 1, out);
    explain(g, dp, s ^ a, depth + 1, out);
}

/// Relations arrive in groups of 1-2; each group is tied to 1-2 earlier relations by ONE hyperedge, like a join whose
/// predicate (or outer-join constraint) needs both of those relations on the same side.
pub(crate) fn gen_hyper(rng: &mut Rng, n: usize) -> Graph {
    let card: Vec<f64> = (0..n)
        .map(|_| 10f64.powf(1.0 + 3.0 * rng.unit()).round())
        .collect();
    let mut edges = Vec::new();
    let mut placed = 0usize;
    while placed < n {
        let g = if n - placed >= 2 && rng.below(2) == 0 {
            2
        } else {
            1
        };
        let group: u32 = (placed..placed + g).fold(0, |m, i| m | 1 << i);
        if g == 2 {
            edges.push(HEdge {
                u: 1 << placed,
                v: 1 << (placed + 1),
                sel: 0.01 + 0.2 * rng.unit(),
            });
        }
        if placed > 0 {
            let want = 1 + rng.below(2.min(placed) as u64) as usize;
            let mut u = 0u32;
            while (u.count_ones() as usize) < want {
                u |= 1 << rng.below(placed as u64);
            }
            edges.push(HEdge {
                u,
                v: group,
                sel: 10f64.powf(-3.0 * rng.unit()),
            });
        }
        placed += g;
    }
    Graph::new(card, edges)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain3() -> Graph {
        let e = |u, v, sel| HEdge { u, v, sel };
        Graph::new(
            vec![10.0, 20.0, 30.0],
            vec![e(0b001, 0b010, 0.1), e(0b010, 0b100, 0.5)],
        )
    }

    #[test]
    fn the_cardinality_of_a_set_does_not_depend_on_the_join_order() {
        let g = chain3();
        assert_eq!(g.card_of[0b011], 10.0 * 20.0 * 0.1);
        assert_eq!(
            g.card_of[0b101],
            10.0 * 30.0,
            "no predicate between R0 and R2: a cross product"
        );
        assert_eq!(g.card_of[0b111], 10.0 * 20.0 * 30.0 * 0.1 * 0.5);
    }

    #[test]
    fn connectivity_and_adjacency_follow_the_edges() {
        let g = chain3();
        assert!(g.simple);
        assert!(g.connected(0b111) && g.connected(0b011));
        assert!(!g.connected(0b101), "R0 and R2 meet only through R1");
        assert_eq!(g.neigh(0b001), 0b010);
        assert!(g.edge_between(0b001, 0b110) && !g.edge_between(0b001, 0b100));
    }

    #[test]
    fn a_hyperedge_needs_its_whole_endpoint_on_one_side() {
        let g = Graph::new(
            vec![1.0; 3],
            vec![HEdge {
                u: 0b011,
                v: 0b100,
                sel: 0.5,
            }],
        );
        assert!(!g.simple);
        assert!(g.edge_between(0b011, 0b100));
        assert!(!g.edge_between(0b001, 0b100), "R2 cannot join R0 alone");
    }
}
