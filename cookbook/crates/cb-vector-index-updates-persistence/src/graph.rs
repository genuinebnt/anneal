//! The proximity graph: one layer, HNSW-style insert with the diversity heuristic, best-first search, and the three
//! delete strategies (tombstone, graph repair, rebuild). It also holds the segment file format, `to_bytes` and
//! `from_bytes`.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::format::{FormatError, Rd, check_crc, crc32};
use crate::util::{F, l2, sort_pairs};

const NONE: u32 = u32::MAX;
/// A single-layer proximity graph over slots `0..n`. `ids[slot]` is the user id; vectors are stored flat in `vecs`.
#[derive(Clone)]
pub(crate) struct Graph {
    dim: usize,
    m: usize,
    vecs: Vec<f32>,
    pub(crate) ids: Vec<u64>,
    pub(crate) nbrs: Vec<Vec<u32>>,
    entry: u32,
    pub(crate) dead: Vec<bool>, // tombstoned: still traversable, never returned
    pub(crate) removed: Vec<bool>, // repaired out: unlinked, unreachable
}

impl Graph {
    pub(crate) fn new(dim: usize, m: usize) -> Self {
        Graph {
            dim,
            m,
            vecs: vec![],
            ids: vec![],
            nbrs: vec![],
            entry: NONE,
            dead: vec![],
            removed: vec![],
        }
    }
    pub(crate) fn n(&self) -> usize {
        self.ids.len()
    }
    pub(crate) fn vec(&self, i: u32) -> &[f32] {
        &self.vecs[i as usize * self.dim..(i as usize + 1) * self.dim]
    }
    fn select(&self, cands: &[(f32, u32)], m: usize) -> Vec<u32> {
        let (mut kept, mut dropped): (Vec<(f32, u32)>, Vec<u32>) = (vec![], vec![]);
        for &(dq, e) in cands {
            if kept.len() >= m {
                break;
            }
            if kept.iter().any(|&(_, r)| l2(self.vec(e), self.vec(r)) < dq) {
                dropped.push(e)
            } else {
                kept.push((dq, e))
            }
        }
        let mut out: Vec<u32> = kept.into_iter().map(|k| k.1).collect();
        let room = m - out.len();
        out.extend(dropped.into_iter().take(room));
        out
    }
    pub(crate) fn insert(&mut self, id: u64, v: &[f32], efc: usize) -> u32 {
        let slot = self.n() as u32;
        let found = if self.entry == NONE {
            vec![]
        } else {
            self.search_raw(v, efc, &|_| true).0
        };
        self.vecs.extend_from_slice(v);
        self.ids.push(id);
        self.nbrs.push(vec![]);
        self.dead.push(false);
        self.removed.push(false);
        if self.entry == NONE {
            self.entry = slot;
            return slot;
        }
        let chosen = self.select(&found, self.m);
        for nb in chosen {
            self.nbrs[slot as usize].push(nb);
            self.nbrs[nb as usize].push(slot);
            if self.nbrs[nb as usize].len() > 2 * self.m {
                self.reselect(nb, &[], 2 * self.m);
            }
        }
        slot
    }
    /// Re-pick owner's links among its current links plus `extra`, nearest first, by the diversity heuristic.
    fn reselect(&mut self, owner: u32, extra: &[u32], cap: usize) {
        let mut pool: Vec<u32> = self.nbrs[owner as usize]
            .iter()
            .chain(extra)
            .copied()
            .filter(|&x| x != owner && !self.removed[x as usize])
            .collect();
        pool.sort();
        pool.dedup();
        let mut c: Vec<(f32, u32)> = pool
            .into_iter()
            .map(|x| (l2(self.vec(owner), self.vec(x)), x))
            .collect();
        sort_pairs(&mut c);
        self.nbrs[owner as usize] = self.select(&c, cap);
    }
    /// Best-first search; `ok(slot)` decides what may be RETURNED, every node is traversed. Returns (nearest-first, distance calls).
    pub(crate) fn search_raw(
        &self,
        q: &[f32],
        ef: usize,
        ok: &dyn Fn(u32) -> bool,
    ) -> (Vec<(f32, u32)>, u64) {
        let mut calls = 0u64;
        if self.entry == NONE {
            return (vec![], 0);
        }
        let mut seen = vec![false; self.n()];
        let mut cand: BinaryHeap<Reverse<(F, u32)>> = BinaryHeap::new();
        let mut res: BinaryHeap<(F, u32)> = BinaryHeap::new();
        seen[self.entry as usize] = true;
        let d0 = F(l2(q, self.vec(self.entry)));
        calls += 1;
        cand.push(Reverse((d0, self.entry)));
        if ok(self.entry) {
            res.push((d0, self.entry));
        }
        while let Some(Reverse((d, u))) = cand.pop() {
            if res.len() >= ef && d > res.peek().unwrap().0 {
                break;
            }
            for &v in &self.nbrs[u as usize] {
                if std::mem::replace(&mut seen[v as usize], true) {
                    continue;
                }
                let dv = F(l2(q, self.vec(v)));
                calls += 1;
                if res.len() < ef || dv < res.peek().unwrap().0 {
                    cand.push(Reverse((dv, v)));
                    if ok(v) {
                        res.push((dv, v));
                        if res.len() > ef {
                            res.pop();
                        }
                    }
                }
            }
        }
        let mut out: Vec<(f32, u32)> = res.into_iter().map(|(d, i)| (d.0, i)).collect();
        sort_pairs(&mut out);
        (out, calls)
    }
    pub(crate) fn search_live(&self, q: &[f32], k: usize, ef: usize) -> (Vec<u64>, u64) {
        let (r, calls) = self.search_raw(q, ef.max(k), &|s| !self.dead[s as usize]);
        (
            r.into_iter()
                .take(k)
                .map(|p| self.ids[p.1 as usize])
                .collect(),
            calls,
        )
    }
    /// Delete strategy (b): repair in-neighbours, then unlink.
    pub(crate) fn delete_repair(&mut self, slot: u32) {
        self.dead[slot as usize] = true;
        let old = std::mem::take(&mut self.nbrs[slot as usize]);
        self.removed[slot as usize] = true;
        let live_old: Vec<u32> = old
            .iter()
            .copied()
            .filter(|&x| !self.removed[x as usize])
            .collect();
        for w in 0..self.n() as u32 {
            if self.removed[w as usize] || !self.nbrs[w as usize].contains(&slot) {
                continue;
            }
            self.nbrs[w as usize].retain(|&x| x != slot);
            self.reselect(w, &live_old, 2 * self.m);
        }
        if self.entry == slot {
            self.entry = live_old
                .first()
                .copied()
                .or_else(|| (0..self.n() as u32).find(|&i| !self.removed[i as usize]))
                .unwrap_or(NONE);
        }
    }
    pub(crate) fn live_ids(&self) -> Vec<(u64, Vec<f32>)> {
        (0..self.n() as u32)
            .filter(|&i| !self.dead[i as usize])
            .map(|i| (self.ids[i as usize], self.vec(i).to_vec()))
            .collect()
    }

    // ---- snapshot format ----
    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"VSEG");
        for x in [
            1u32,
            self.dim as u32,
            self.m as u32,
            self.n() as u32,
            self.entry,
        ] {
            b.extend_from_slice(&x.to_le_bytes());
        }
        for id in &self.ids {
            b.extend_from_slice(&id.to_le_bytes());
        }
        for x in &self.vecs {
            b.extend_from_slice(&x.to_bits().to_le_bytes()); // bit patterns, so -0.0 and NaN payloads survive
        }
        for l in &self.nbrs {
            b.extend_from_slice(&(l.len() as u16).to_le_bytes());
            for x in l {
                b.extend_from_slice(&x.to_le_bytes());
            }
        }
        let c = crc32(&b);
        b.extend_from_slice(&c.to_le_bytes());
        b
    }
    pub(crate) fn from_bytes(bytes: &[u8]) -> Result<Graph, FormatError> {
        if bytes.len() < 4 || &bytes[..4] != b"VSEG" {
            return Err(FormatError::BadMagic);
        }
        let body = check_crc(bytes)?; // checksum first: nothing below trusts a corrupt length field
        let mut r = Rd::new(body, 4);
        let version = r.u32()?;
        if version != 1 {
            return Err(FormatError::Version(version));
        }
        let (dim, m, n, entry) = (
            r.u32()? as usize,
            r.u32()? as usize,
            r.u32()? as usize,
            r.u32()?,
        );
        if dim == 0 || (entry != NONE && entry as usize >= n) {
            return Err(FormatError::Corrupt("dim or entry"));
        }
        let mut g = Graph::new(dim, m);
        g.entry = entry;
        for _ in 0..n {
            g.ids.push(r.u64()?);
        }
        for _ in 0..n * dim {
            g.vecs.push(f32::from_bits(r.u32()?));
        }
        for _ in 0..n {
            let deg = r.u16()? as usize;
            let mut l = Vec::with_capacity(deg);
            for _ in 0..deg {
                let x = r.u32()?;
                if x as usize >= n {
                    return Err(FormatError::Corrupt("neighbour out of range"));
                }
                l.push(x);
            }
            g.nbrs.push(l);
        }
        if r.pos() != body.len() {
            return Err(FormatError::Corrupt("trailing bytes"));
        }
        g.dead = vec![false; n];
        g.removed = vec![false; n];
        Ok(g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::Rng;

    fn line_graph(n: usize) -> Graph {
        let mut g = Graph::new(2, 4);
        let mut rng = Rng::new(7);
        for i in 0..n {
            g.insert(i as u64, &[i as f32, rng.gauss() * 0.01], 32);
        }
        g
    }

    #[test]
    fn a_tombstone_is_traversed_but_never_returned() {
        let mut g = line_graph(50);
        g.dead[20] = true;
        let (ids, _) = g.search_live(&[20.0, 0.0], 3, 16);
        assert!(!ids.contains(&20));
        assert_eq!(ids.len(), 3);
        assert!(
            !g.nbrs[20].is_empty(),
            "a tombstone keeps its links: it is still a bridge"
        );
    }

    #[test]
    fn repair_unlinks_the_node_and_keeps_its_neighbours_reachable() {
        let mut g = line_graph(50);
        g.delete_repair(20);
        assert!(g.nbrs[20].is_empty());
        assert!(g.nbrs.iter().all(|l| !l.contains(&20)));
        for target in [19u64, 21] {
            let (ids, _) = g.search_live(&[target as f32, 0.0], 1, 16);
            assert_eq!(ids, vec![target]);
        }
    }

    #[test]
    fn the_segment_format_round_trips_and_rejects_bad_headers() {
        let g = line_graph(30);
        let bytes = g.to_bytes();
        let back = Graph::from_bytes(&bytes).unwrap();
        assert_eq!(back.to_bytes(), bytes);
        assert_eq!(Graph::from_bytes(b"VSE").err(), Some(FormatError::BadMagic));
        let mut bad = bytes.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(matches!(
            Graph::from_bytes(&bad),
            Err(FormatError::Checksum { .. })
        ));
    }
}
