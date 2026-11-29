//! The bounding volume hierarchy, stored flat: a binary tree of axis-aligned boxes over the primitives, median split
//! on the longest centroid axis. Depth-first layout: the left child is the next node, the right child's index is
//! stored. `box_hit` is the slab test the traversal in `scene.rs` uses.

use crate::math::{Vec3, v3};
use crate::shapes::Prim;

#[derive(Clone, Copy)]
pub(crate) struct Node {
    pub(crate) lo: Vec3,
    pub(crate) hi: Vec3,
    /// leaf: first index into `order`; inner: index of the right child (left child = this index + 1)
    pub(crate) a: u32,
    /// leaf: number of prims (> 0); inner: 0
    pub(crate) n: u32,
    pub(crate) axis: u8,
}
pub(crate) struct Bvh {
    pub(crate) nodes: Vec<Node>,
    pub(crate) order: Vec<u32>, // prim indices in leaf order
}
impl Bvh {
    const LEAF: usize = 4;
    /// A tree over no primitives: what a scene holds until `Scene::finish` builds the real one.
    pub(crate) fn empty() -> Bvh {
        Bvh {
            nodes: vec![],
            order: vec![],
        }
    }
    pub(crate) fn build(prims: &[Prim]) -> Bvh {
        let bounds: Vec<(Vec3, Vec3)> = prims.iter().map(|p| p.bounds()).collect();
        let cent: Vec<Vec3> = bounds.iter().map(|(l, h)| (*l + *h) * 0.5).collect();
        let mut ids: Vec<u32> = (0..prims.len() as u32).collect();
        let mut bvh = Bvh {
            nodes: vec![],
            order: vec![],
        };
        if !prims.is_empty() {
            bvh.rec(&mut ids, &bounds, &cent);
        }
        bvh
    }
    fn rec(&mut self, ids: &mut [u32], bounds: &[(Vec3, Vec3)], cent: &[Vec3]) -> usize {
        let (mut lo, mut hi) = (
            v3(f64::MAX, f64::MAX, f64::MAX),
            v3(f64::MIN, f64::MIN, f64::MIN),
        );
        let (mut clo, mut chi) = (lo, hi);
        for &i in ids.iter() {
            lo = lo.min(bounds[i as usize].0);
            hi = hi.max(bounds[i as usize].1);
            clo = clo.min(cent[i as usize]);
            chi = chi.max(cent[i as usize]);
        }
        let me = self.nodes.len();
        if ids.len() <= Self::LEAF {
            self.nodes.push(Node {
                lo,
                hi,
                a: self.order.len() as u32,
                n: ids.len() as u32,
                axis: 0,
            });
            self.order.extend_from_slice(ids);
            return me;
        }
        let ext = chi - clo;
        let axis = if ext.x >= ext.y && ext.x >= ext.z {
            0
        } else if ext.y >= ext.z {
            1
        } else {
            2
        };
        // median split: sort by centroid along the axis (index breaks ties so the build is deterministic)
        ids.sort_by(|&p, &q| {
            cent[p as usize]
                .get(axis)
                .total_cmp(&cent[q as usize].get(axis))
                .then(p.cmp(&q))
        });
        self.nodes.push(Node {
            lo,
            hi,
            a: 0,
            n: 0,
            axis: axis as u8,
        });
        let mid = ids.len() / 2;
        let (l, r) = ids.split_at_mut(mid);
        self.rec(l, bounds, cent);
        let right = self.rec(r, bounds, cent);
        self.nodes[me].a = right as u32;
        me
    }
    pub(crate) fn max_depth(&self) -> usize {
        fn go(b: &Bvh, i: usize) -> usize {
            let n = &b.nodes[i];
            if n.n > 0 {
                1
            } else {
                1 + go(b, i + 1).max(go(b, n.a as usize))
            }
        }
        if self.nodes.is_empty() {
            0
        } else {
            go(self, 0)
        }
    }
}

/// Slab test against a node box limited to [0, tmax].
pub(crate) fn box_hit(lo: Vec3, hi: Vec3, o: Vec3, inv: Vec3, tmax: f64) -> bool {
    let (mut t0, mut t1) = (0.0f64, tmax);
    for ax in 0..3 {
        let (mut a, mut b) = (
            (lo.get(ax) - o.get(ax)) * inv.get(ax),
            (hi.get(ax) - o.get(ax)) * inv.get(ax),
        );
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Rng, v3};
    use crate::shapes::Shape;

    #[test]
    fn every_primitive_sits_in_exactly_one_small_leaf() {
        let mut g = Rng(11);
        let prims: Vec<Prim> = (0..300)
            .map(|_| Prim {
                shape: Shape::Sphere {
                    c: v3(g.f() * 10.0, g.f() * 10.0, g.f() * 10.0),
                    r: 0.2,
                },
                mat: 0,
            })
            .collect();
        let bvh = Bvh::build(&prims);
        let mut order = bvh.order.clone();
        order.sort();
        assert_eq!(order, (0..300).collect::<Vec<u32>>());
        assert!(bvh.nodes.iter().all(|n| n.n as usize <= Bvh::LEAF));
        assert!(
            bvh.max_depth() <= 10,
            "a median split keeps the tree balanced"
        );
    }

    #[test]
    fn the_slab_test_sees_boxes_ahead_and_misses_boxes_behind() {
        let (lo, hi) = (v3(-1.0, -1.0, 4.0), v3(1.0, 1.0, 6.0));
        let inv = |d: Vec3| v3(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        let ahead = inv(v3(0.0, 0.0, 1.0));
        assert!(box_hit(lo, hi, Vec3::ZERO, ahead, f64::INFINITY));
        assert!(
            !box_hit(lo, hi, Vec3::ZERO, ahead, 3.0),
            "closer than the box"
        );
        assert!(!box_hit(
            lo,
            hi,
            Vec3::ZERO,
            inv(v3(0.0, 0.0, -1.0)),
            f64::INFINITY
        ));
    }
}
