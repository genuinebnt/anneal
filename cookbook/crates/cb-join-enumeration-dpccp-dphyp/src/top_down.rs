//! Top-down enumeration: memoised recursion on a set, asking a partitioning function for its splits (generate-and-test,
//! or branching on a connected side). Then the memo-less brute force that every algorithm is checked against.

use std::collections::HashMap;

use crate::graph::Graph;
use crate::util::{INF, bits, subsets};

struct TopDown<'a> {
    g: &'a Graph,
    memo: HashMap<u32, f64>,
    branch: bool, // false: generate-and-test partitioning, true: connected-side branching
    checks: u64,
    pairs: u64,
}

impl TopDown<'_> {
    fn best(&mut self, s: u32) -> f64 {
        if s.count_ones() == 1 {
            return 0.0;
        }
        if let Some(&c) = self.memo.get(&s) {
            return c;
        }
        let parts = if self.branch {
            self.parts_branch(s)
        } else {
            self.parts_naive(s)
        };
        let mut best = INF;
        for (a, b) in parts {
            self.pairs += 1;
            let c = self.best(a) + self.best(b) + self.g.card_of[s as usize];
            best = best.min(c);
        }
        self.memo.insert(s, best);
        best
    }

    /// Generate all 2^(|S|-1)-1 splits, test both halves for connectedness.
    fn parts_naive(&mut self, s: u32) -> Vec<(u32, u32)> {
        let low = s.isolate_lowest_one();
        let rest = s ^ low;
        let mut out = Vec::new();
        for sub in std::iter::once(0).chain(subsets(rest)) {
            let a = low | sub;
            let b = s ^ a;
            if b == 0 {
                continue;
            }
            self.checks += 1;
            if self.g.connected(a) && self.g.connected(b) {
                out.push((a, b));
            }
        }
        out
    }

    fn parts_branch(&mut self, s: u32) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        self.grow(s, s.isolate_lowest_one(), 0, &mut out);
        out
    }

    /// Enumerate every connected C that contains the lowest node, once: extend by a neighbour v, recurse, then forbid v
    /// for the remaining siblings. Only the complement needs a connectivity test.
    fn grow(&mut self, s: u32, c: u32, x: u32, out: &mut Vec<(u32, u32)>) {
        let rest = s ^ c;
        if rest != 0 {
            self.checks += 1;
            if self.g.connected(rest) {
                out.push((c, rest));
            }
        }
        let mut excluded = x;
        for v in bits(self.g.neigh(c) & s & !x) {
            self.grow(s, c | (1 << v), excluded, out);
            excluded |= 1 << v;
        }
    }
}

pub(crate) fn top_down(g: &Graph, branch: bool) -> (f64, u64, u64) {
    let mut td = TopDown {
        g,
        memo: HashMap::new(),
        branch,
        checks: 0,
        pairs: 0,
    };
    let c = td.best(g.full());
    (c, td.pairs, td.checks)
}

// ---------- memo-less brute force: the independent oracle ----------
pub(crate) fn brute(g: &Graph, s: u32) -> Option<f64> {
    if s.count_ones() == 1 {
        return Some(0.0);
    }
    let low = s.isolate_lowest_one();
    let mut best: Option<f64> = None;
    for sub in std::iter::once(0).chain(subsets(s ^ low)) {
        let (a, b) = (low | sub, s ^ (low | sub));
        if b == 0 || !g.edge_between(a, b) {
            continue;
        }
        if let (Some(x), Some(y)) = (brute(g, a), brute(g, b)) {
            let c = x + y + g.card_of[s as usize];
            best = Some(best.map_or(c, |p: f64| p.min(c)));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bottom_up::dp_ccp;
    use crate::graph::HEdge;

    #[test]
    fn both_partitioners_reach_the_bottom_up_optimum_on_a_cycle() {
        let e = |a: u32, b: u32| HEdge {
            u: 1 << a,
            v: 1 << b,
            sel: 0.05,
        };
        let g = Graph::new(
            vec![100.0, 50.0, 20.0, 80.0],
            vec![e(0, 1), e(1, 2), e(2, 3), e(3, 0)],
        );
        let opt = dp_ccp(&g).best(&g);
        let (naive, branch) = (top_down(&g, false), top_down(&g, true));
        assert_eq!((naive.0, branch.0), (opt, opt));
        assert_eq!(naive.1, branch.1, "the same pairs reach the cost function");
        assert!(branch.2 < naive.2, "branching tests fewer splits");
        assert_eq!(brute(&g, g.full()), Some(opt));
    }

    #[test]
    fn brute_force_finds_no_plan_without_a_connecting_edge() {
        let g = Graph::new(vec![1.0, 1.0], vec![]);
        assert_eq!(brute(&g, g.full()), None);
    }
}
