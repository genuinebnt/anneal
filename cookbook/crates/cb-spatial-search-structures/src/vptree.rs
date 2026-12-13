//! Section 6: the VP-tree (vantage point): split by distance to a pivot, inside or outside the median radius mu. It
//! needs only a metric, so the same code indexes Euclidean vectors and strings.

use std::collections::BinaryHeap;

use crate::rng::Rng;

const NONE: usize = usize::MAX;
struct VpNode {
    item: usize,
    mu: f64,
    left: usize,  // distance <= mu
    right: usize, // distance >= mu
}

pub struct VpTree {
    nodes: Vec<VpNode>,
    root: usize,
}

impl VpTree {
    pub fn build(items: Vec<usize>, dist: &impl Fn(usize, usize) -> f64, rng: &mut Rng) -> Self {
        let mut t = VpTree {
            nodes: vec![],
            root: NONE,
        };
        t.root = t.rec(items, dist, rng);
        t
    }
    fn rec(
        &mut self,
        mut items: Vec<usize>,
        dist: &impl Fn(usize, usize) -> f64,
        rng: &mut Rng,
    ) -> usize {
        if items.is_empty() {
            return NONE;
        }
        let pick = rng.below(items.len() as u64) as usize;
        let vp = items.swap_remove(pick);
        if items.is_empty() {
            self.nodes.push(VpNode {
                item: vp,
                mu: 0.0,
                left: NONE,
                right: NONE,
            });
            return self.nodes.len() - 1;
        }
        let mut ds: Vec<(f64, usize)> = items.iter().map(|&i| (dist(vp, i), i)).collect();
        let m = ds.len() / 2;
        ds.select_nth_unstable_by(m, |a, b| a.0.total_cmp(&b.0));
        let mu = ds[m].0;
        let right: Vec<usize> = ds[m..].iter().map(|x| x.1).collect();
        let left: Vec<usize> = ds[..m].iter().map(|x| x.1).collect();
        let (l, r) = (self.rec(left, dist, rng), self.rec(right, dist, rng));
        self.nodes.push(VpNode {
            item: vp,
            mu,
            left: l,
            right: r,
        });
        self.nodes.len() - 1
    }
    /// k nearest by the query-distance closure; returns (sorted (dist,item), distance evaluations).
    pub fn knn(&self, qd: &impl Fn(usize) -> f64, k: usize) -> (Vec<(f64, usize)>, u64) {
        let mut heap: BinaryHeap<(u64, usize)> = BinaryHeap::new();
        let mut calls = 0;
        if k > 0 {
            self.search(self.root, qd, k, &mut heap, &mut calls);
        }
        let mut v: Vec<(f64, usize)> = heap
            .into_iter()
            .map(|(b, i)| (f64::from_bits(b), i))
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        (v, calls)
    }
    fn search(
        &self,
        n: usize,
        qd: &impl Fn(usize) -> f64,
        k: usize,
        heap: &mut BinaryHeap<(u64, usize)>,
        calls: &mut u64,
    ) {
        if n == NONE {
            return;
        }
        let node = &self.nodes[n];
        let d = qd(node.item);
        *calls += 1;
        if heap.len() < k {
            heap.push((d.to_bits(), node.item));
        } else if d < f64::from_bits(heap.peek().unwrap().0) {
            heap.pop();
            heap.push((d.to_bits(), node.item));
        }
        let tau = |h: &BinaryHeap<(u64, usize)>| {
            if h.len() < k {
                f64::INFINITY
            } else {
                f64::from_bits(h.peek().unwrap().0)
            }
        };
        if d < node.mu {
            if d - tau(heap) <= node.mu {
                self.search(node.left, qd, k, heap, calls);
            }
            if d + tau(heap) >= node.mu {
                self.search(node.right, qd, k, heap, calls);
            }
        } else {
            if d + tau(heap) >= node.mu {
                self.search(node.right, qd, k, heap, calls);
            }
            if d - tau(heap) <= node.mu {
                self.search(node.left, qd, k, heap, calls);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knn_on_a_line_returns_the_closest_numbers_in_order() {
        let apart = |a: usize, b: usize| a.abs_diff(b) as f64;
        let vp = VpTree::build((0..100).collect(), &apart, &mut Rng::new(7));
        let (got, evals) = vp.knn(&|i| (i as f64 - 41.2).abs(), 3);
        let items: Vec<usize> = got.iter().map(|g| g.1).collect();
        assert_eq!(items, [41, 42, 40]);
        assert!(evals < 100, "pruning skipped some items: {evals}");
    }

    #[test]
    fn an_empty_tree_answers_nothing() {
        let vp = VpTree::build(vec![], &|_, _| 0.0, &mut Rng::new(1));
        assert!(vp.knn(&|_| 0.0, 3).0.is_empty());
    }
}
