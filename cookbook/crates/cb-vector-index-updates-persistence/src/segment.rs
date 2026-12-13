//! A segment: an immutable graph plus its "live docs" bits, the only part that changes after the build. `Cfg` holds
//! the knobs a segment is built and searched with.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use crate::graph::Graph;
use crate::util::{l2, sort_pairs};

/// The knobs of a store: dimension, graph degree `m`, build and search beam widths, when the memtable is flushed, and
/// below how many vectors a segment is scanned instead of searched as a graph.
#[derive(Clone)]
pub(crate) struct Cfg {
    pub(crate) dim: usize,
    pub(crate) m: usize,
    pub(crate) efc: usize,
    pub(crate) ef: usize,
    pub(crate) flush_at: usize,
    pub(crate) flat_threshold: usize,
}

/// One immutable segment, generation `gid`. Only `dead` changes after the build.
pub(crate) struct Segment {
    pub(crate) gid: u64,
    pub(crate) graph: Graph,
    pub(crate) slot_of: HashMap<u64, u32>,
    pub(crate) dead: Vec<AtomicBool>, // "live docs": the only mutable part, set lock-free
}

impl Segment {
    pub(crate) fn from_graph(gid: u64, graph: Graph) -> Segment {
        let slot_of = graph
            .ids
            .iter()
            .enumerate()
            .map(|(s, id)| (*id, s as u32))
            .collect();
        let dead = (0..graph.n()).map(|_| AtomicBool::new(false)).collect();
        Segment {
            gid,
            graph,
            slot_of,
            dead,
        }
    }
    pub(crate) fn build(gid: u64, dim: usize, items: &[(u64, Vec<f32>)], cfg: &Cfg) -> Segment {
        let mut g = Graph::new(dim, cfg.m);
        for (id, v) in items {
            g.insert(*id, v, cfg.efc);
        }
        Segment::from_graph(gid, g)
    }
    pub(crate) fn is_dead(&self, slot: u32) -> bool {
        self.dead[slot as usize].load(Relaxed)
    }
    pub(crate) fn live_count(&self) -> usize {
        self.dead.iter().filter(|d| !d.load(Relaxed)).count()
    }
    pub(crate) fn search(&self, q: &[f32], k: usize, cfg: &Cfg) -> (Vec<(f32, u64)>, u64) {
        let g = &self.graph;
        if g.n() <= cfg.flat_threshold {
            let mut v: Vec<(f32, u64)> = (0..g.n() as u32)
                .filter(|&s| !self.is_dead(s))
                .map(|s| (l2(q, g.vec(s)), g.ids[s as usize]))
                .collect();
            sort_pairs(&mut v);
            v.truncate(k);
            return (v, g.n() as u64);
        }
        let (r, calls) = g.search_raw(q, cfg.ef.max(k), &|s| !self.is_dead(s));
        (
            r.into_iter()
                .take(k)
                .map(|(d, s)| (d, g.ids[s as usize]))
                .collect(),
            calls,
        )
    }
}
