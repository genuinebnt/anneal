//! The four bottom-up dynamic programs. They fill the same table with the same optimum and differ only in how they
//! walk the subsets: DPsize by plan size, DPsub by subset, DPccp by connected-subgraph / complement pairs
//! (EnumerateCsg / EnumerateCmp from the paper), and DPhyp, the same walk over hyperedges.

use crate::graph::{Dp, Graph};
use crate::util::{bits, bmin, bset, subsets};

// ---------- DPsize ----------
pub(crate) fn dp_size(g: &Graph) -> Dp {
    let mut dp = Dp::new(g);
    let mut by_size: Vec<Vec<u32>> = vec![Vec::new(); g.n + 1];
    by_size[1] = (0..g.n).map(|i| 1u32 << i).collect();
    for s in 2..=g.n {
        for s1 in 1..s {
            let s2 = s - s1;
            for &a in &by_size[s1] {
                for &b in &by_size[s2] {
                    dp.checks += 1;
                    if a & b != 0 || !g.edge_between(a, b) {
                        continue;
                    }
                    dp.relax(g, a, b);
                }
            }
        }
        // plans of size s now exist exactly for the connected subsets of size s
        by_size[s] = (1..=g.full())
            .filter(|m| m.count_ones() as usize == s && dp.cost[*m as usize].is_finite())
            .collect();
    }
    dp.pairs /= 2; // every unordered pair was seen as (a,b) and (b,a)
    dp
}

// ---------- DPsub ----------
pub(crate) fn dp_sub(g: &Graph) -> Dp {
    let mut dp = Dp::new(g);
    for s in 1..=g.full() {
        if s.count_ones() < 2 {
            continue;
        }
        let low = s.isolate_lowest_one(); // S1 always holds the lowest bit: each unordered split is tried once
        let rest = s ^ low;
        let mut sub = rest;
        loop {
            let a = low | sub;
            let b = s ^ a;
            if b != 0 {
                dp.checks += 1;
                if dp.cost[a as usize].is_finite()
                    && dp.cost[b as usize].is_finite()
                    && g.edge_between(a, b)
                {
                    dp.relax(g, a, b);
                }
            }
            if sub == 0 {
                break;
            }
            sub = (sub - 1) & rest;
        }
    }
    dp
}

// ---------- DPccp: EnumerateCsg / EnumerateCmp exactly as in the paper ----------
struct Ccp<'a> {
    g: &'a Graph,
    dp: Dp,
}

impl Ccp<'_> {
    fn solve(mut self) -> Dp {
        assert!(self.g.simple, "DPccp needs a simple graph");
        for i in (0..self.g.n as u32).rev() {
            self.emit_csg(1 << i);
            self.enumerate_csg_rec(1 << i, bset(i));
        }
        self.dp
    }

    /// Grow connected subgraph `s` by every non-empty subset of its not-yet-forbidden neighbours; X forbids nodes that
    /// would let the same csg be reached from a different start node.
    fn enumerate_csg_rec(&mut self, s: u32, x: u32) {
        let n = self.g.neigh(s) & !x;
        for sub in subsets(n) {
            self.emit_csg(s | sub);
        }
        for sub in subsets(n) {
            self.enumerate_csg_rec(s | sub, x | n);
        }
    }

    /// For csg `s1`: every neighbour node is a seed of a complement, forbidding smaller neighbours to avoid duplicates.
    fn emit_csg(&mut self, s1: u32) {
        let x = s1 | bmin(s1);
        let n = self.g.neigh(s1) & !x;
        let mut seeds: Vec<u32> = bits(n).collect();
        seeds.reverse();
        for v in seeds {
            self.emit_pair(s1, 1 << v);
            self.enumerate_cmp_rec(s1, 1 << v, x | (bset(v) & n));
        }
    }

    fn enumerate_cmp_rec(&mut self, s1: u32, s2: u32, x: u32) {
        let n = self.g.neigh(s2) & !x;
        for sub in subsets(n) {
            self.emit_pair(s1, s2 | sub);
        }
        for sub in subsets(n) {
            self.enumerate_cmp_rec(s1, s2 | sub, x | n);
        }
    }

    fn emit_pair(&mut self, s1: u32, s2: u32) {
        self.dp.checks += 1; // every call is a useful pair: checks == pairs
        self.dp.relax(self.g, s1, s2);
    }
}

pub(crate) fn dp_ccp(g: &Graph) -> Dp {
    Ccp { g, dp: Dp::new(g) }.solve()
}

// ---------- DPhyp: the same walk over hyperedges ----------
struct Hyp<'a> {
    g: &'a Graph,
    dp: Dp,
}

impl Hyp<'_> {
    fn solve(mut self) -> Dp {
        for i in (0..self.g.n as u32).rev() {
            self.emit_csg(1 << i);
            self.csg_rec(1 << i, bset(i));
        }
        self.dp
    }

    /// Neighbourhood of `s` avoiding `x`: for each hyperedge whose near end lies inside `s` and whose far end is untouched,
    /// the far end is a candidate; subsumed candidates (strict supersets of another) are dropped and each survivor is
    /// represented by its minimal node. Reaching the whole hypernode happens through the recursion.
    fn neighborhood(&self, s: u32, x: u32) -> u32 {
        let forbidden = s | x;
        let mut cands: Vec<u32> = Vec::new();
        for e in &self.g.edges {
            for (near, far) in [(e.u, e.v), (e.v, e.u)] {
                if near & s == near && far & forbidden == 0 {
                    cands.push(far);
                }
            }
        }
        let mut reps = 0;
        for &c in &cands {
            if !cands.iter().any(|&d| d != c && d & c == d) {
                reps |= c.isolate_lowest_one();
            }
        }
        reps
    }

    fn csg_rec(&mut self, s: u32, x: u32) {
        let n = self.neighborhood(s, x);
        for sub in subsets(n) {
            // only subsets that are themselves connected (have a plan) are csgs
            if self.dp.cost[(s | sub) as usize].is_finite() {
                self.emit_csg(s | sub);
            }
        }
        for sub in subsets(n) {
            self.csg_rec(s | sub, x | n);
        }
    }

    fn emit_csg(&mut self, s1: u32) {
        let x = s1 | bmin(s1);
        let n = self.neighborhood(s1, x);
        let mut seeds: Vec<u32> = bits(n).collect();
        seeds.reverse();
        for v in seeds {
            let s2 = 1u32 << v;
            self.dp.checks += 1;
            if self.g.edge_between(s1, s2) {
                self.dp.relax(self.g, s1, s2);
            }
            self.cmp_rec(s1, s2, x | (bset(v) & n));
        }
    }

    fn cmp_rec(&mut self, s1: u32, s2: u32, x: u32) {
        let n = self.neighborhood(s2, x);
        for sub in subsets(n) {
            let t = s2 | sub;
            self.dp.checks += 1;
            if self.dp.cost[t as usize].is_finite() && self.g.edge_between(s1, t) {
                self.dp.relax(self.g, s1, t);
            }
        }
        for sub in subsets(n) {
            self.cmp_rec(s1, s2 | sub, x | n);
        }
    }
}

pub(crate) fn dp_hyp(g: &Graph) -> Dp {
    Hyp { g, dp: Dp::new(g) }.solve()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::HEdge;

    #[test]
    fn all_four_agree_on_a_chain_and_dpccp_wastes_nothing() {
        let e = |u, v, sel| HEdge { u, v, sel };
        let g = Graph::new(
            vec![10.0, 1000.0, 10.0],
            vec![e(0b001, 0b010, 0.001), e(0b010, 0b100, 0.001)],
        );
        let (size, sub, ccp, hyp) = (dp_size(&g), dp_sub(&g), dp_ccp(&g), dp_hyp(&g));
        // (R0 R1) R2 and R0 (R1 R2) both cost 10 + 0.1: the intermediate holds 10 rows, the result 0.1.
        assert!((ccp.best(&g) - 10.1).abs() < 1e-9);
        for dp in [&size, &sub, &hyp] {
            assert_eq!(dp.best(&g), ccp.best(&g));
            assert_eq!(
                dp.pairs, 4,
                "a chain of 3 has (27 - 3) / 6 = 4 csg-cmp pairs"
            );
        }
        assert_eq!(ccp.checks, ccp.pairs);
        assert!(size.checks > ccp.checks && sub.checks > ccp.checks);
    }
}
