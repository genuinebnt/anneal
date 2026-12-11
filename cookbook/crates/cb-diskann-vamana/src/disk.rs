//! The disk index: what DiskANN keeps where, and what a query reads.
//!
//! In RAM: the product-quantized code of every vector (8 bytes each here) and the entry point. On the "SSD": for each node one *record* holding its full
//! vector and its neighbour list, packed into 4 KiB sectors. The navigation uses only RAM (codes give approximate distances to the neighbours); a node must be
//! *read* to learn its neighbours, and that read also delivers the full vector, which is used to re-rank.
use crate::data::Mat;
use crate::pq::Pq;
use crate::vamana::Graph;
use std::collections::{HashMap, HashSet, VecDeque};

pub const SECTOR: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layout {
    /// node `i` in slot `i`
    Identity,
    /// nodes in breadth-first order from the entry point, so a node tends to share a sector with its neighbours
    Bfs,
}

#[derive(Default, Clone, Debug)]
pub struct Stats {
    /// 4 KiB sectors read from the device (a sector holding two wanted nodes is one read)
    pub sector_reads: u64,
    /// rounds of reads: each round issues up to `w` reads at once and waits for them all
    pub round_trips: u64,
    /// node records served from the in-RAM hot cache instead of the device
    pub cache_hits: u64,
    pub expanded: u64,
}

pub struct DiskIndex {
    pub dim: usize,
    pub r: usize,
    pub per_sector: usize,
    slot_of: Vec<u32>,
    sectors: Vec<Vec<u8>>,
    pq: Pq,
    codes: Vec<u8>,
    medoid: u32,
    cache: HashMap<u32, (Vec<f32>, Vec<u32>)>,
}

pub struct Answer {
    pub ids: Vec<u32>,
    pub stats: Stats,
}

fn record_bytes(dim: usize, r: usize) -> usize {
    4 * dim + 4 + 4 * r
}

impl DiskIndex {
    pub fn new(data: &Mat, g: &Graph, pq: Pq, layout: Layout) -> DiskIndex {
        let rec = record_bytes(data.dim, g.r);
        assert!(rec <= SECTOR, "a node record must fit in one sector");
        let per_sector = SECTOR / rec;
        let n = data.n;
        let order: Vec<u32> = match layout {
            Layout::Identity => (0..n as u32).collect(),
            Layout::Bfs => {
                let mut seen = vec![false; n];
                let mut order = Vec::with_capacity(n);
                let mut q = VecDeque::new();
                q.push_back(g.medoid);
                seen[g.medoid as usize] = true;
                while let Some(x) = q.pop_front() {
                    order.push(x);
                    for &y in &g.nbrs[x as usize] {
                        if !seen[y as usize] {
                            seen[y as usize] = true;
                            q.push_back(y);
                        }
                    }
                }
                order.extend((0..n as u32).filter(|&i| !seen[i as usize]));
                order
            }
        };
        let mut slot_of = vec![0u32; n];
        for (slot, &node) in order.iter().enumerate() {
            slot_of[node as usize] = slot as u32;
        }
        let mut sectors = vec![vec![0u8; SECTOR]; n.div_ceil(per_sector)];
        for (slot, &node) in order.iter().enumerate() {
            let (s, within) = (slot / per_sector, slot % per_sector);
            let buf = &mut sectors[s][within * rec..(within + 1) * rec];
            let mut at = 0;
            for &x in data.row(node as usize) {
                buf[at..at + 4].copy_from_slice(&x.to_le_bytes());
                at += 4;
            }
            let nb = &g.nbrs[node as usize];
            buf[at..at + 4].copy_from_slice(&(nb.len() as u32).to_le_bytes());
            at += 4;
            for &y in nb {
                buf[at..at + 4].copy_from_slice(&y.to_le_bytes());
                at += 4;
            }
        }
        let codes: Vec<u8> = (0..n).flat_map(|i| pq.encode(data.row(i))).collect();
        DiskIndex { dim: data.dim, r: g.r, per_sector, slot_of, sectors, pq, codes, medoid: g.medoid, cache: HashMap::new() }
    }

    pub fn sector_count(&self) -> usize {
        self.sectors.len()
    }

    pub fn ram_bytes(&self) -> usize {
        self.codes.len() + self.cache.len() * (4 * self.dim + 4 * self.r)
    }

    pub fn disk_bytes(&self) -> usize {
        self.sectors.len() * SECTOR
    }

    fn sector_of(&self, node: u32) -> usize {
        self.slot_of[node as usize] as usize / self.per_sector
    }

    /// Read a node's record (vector and neighbour list) out of its sector.
    pub fn record(&self, node: u32) -> (Vec<f32>, Vec<u32>) {
        let rec = record_bytes(self.dim, self.r);
        let slot = self.slot_of[node as usize] as usize;
        let buf = &self.sectors[slot / self.per_sector][(slot % self.per_sector) * rec..][..rec];
        let f = |i: usize| f32::from_le_bytes(buf[i * 4..i * 4 + 4].try_into().unwrap());
        let u = |i: usize| u32::from_le_bytes(buf[i * 4..i * 4 + 4].try_into().unwrap());
        let v: Vec<f32> = (0..self.dim).map(f).collect();
        let deg = u(self.dim) as usize;
        let nb: Vec<u32> = (0..deg).map(|j| u(self.dim + 1 + j)).collect();
        (v, nb)
    }

    /// Keep the records of every node within `depth` hops of the entry point in RAM. Every query starts there, so these are the nodes it reads most.
    pub fn set_cache(&mut self, depth: usize) {
        self.cache.clear();
        let mut seen = HashSet::new();
        let mut frontier = vec![self.medoid];
        seen.insert(self.medoid);
        for _ in 0..=depth {
            let mut next = Vec::new();
            for &x in &frontier {
                let (v, nb) = self.record(x);
                for &y in &nb {
                    if seen.insert(y) {
                        next.push(y);
                    }
                }
                self.cache.insert(x, (v, nb));
            }
            frontier = next;
        }
    }

    pub fn cache_nodes(&self) -> usize {
        self.cache.len()
    }

    /// Beam search. Keep a list of the best `l` nodes by *approximate* distance. Each round, take up to `w` of the closest unexpanded ones and read them in one batch;
    /// reading gives each node's exact distance (for the final ranking) and its neighbours, which are scored from the RAM codes and added to the list.
    pub fn search(&self, q: &[f32], k: usize, l: usize, w: usize) -> Answer {
        let table = self.pq.table(q);
        let approx = |x: u32| self.pq.adc(&table, &self.codes[x as usize * self.pq.m..(x as usize + 1) * self.pq.m]);
        let mut st = Stats::default();
        let mut list: Vec<(f32, u32, bool)> = vec![(approx(self.medoid), self.medoid, false)];
        let mut seen: HashSet<u32> = HashSet::new();
        seen.insert(self.medoid);
        let mut exact: Vec<(f32, u32)> = Vec::new();
        loop {
            let batch: Vec<usize> = list.iter().enumerate().filter(|(_, e)| !e.2).map(|(i, _)| i).take(w).collect();
            if batch.is_empty() {
                break;
            }
            let nodes: Vec<u32> = batch.iter().map(|&i| list[i].1).collect();
            for &i in &batch {
                list[i].2 = true;
            }
            // one round: the distinct sectors of the nodes that are not cached
            let mut wanted: HashSet<usize> = HashSet::new();
            for &x in &nodes {
                if self.cache.contains_key(&x) {
                    st.cache_hits += 1;
                } else {
                    wanted.insert(self.sector_of(x));
                }
            }
            if !wanted.is_empty() {
                st.sector_reads += wanted.len() as u64;
                st.round_trips += 1;
            }
            for x in nodes {
                let (v, nb) = match self.cache.get(&x) {
                    Some(c) => c.clone(),
                    None => self.record(x),
                };
                st.expanded += 1;
                exact.push((crate::l2(q, &v), x));
                for y in nb {
                    if seen.insert(y) {
                        let d = approx(y);
                        let pos = list.partition_point(|e| e.0 < d);
                        if pos < l {
                            list.insert(pos, (d, y, false));
                            list.truncate(l);
                        }
                    }
                }
            }
        }
        exact.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        Answer { ids: exact.into_iter().take(k).map(|e| e.1).collect(), stats: st }
    }

    /// The same search, ranked by the approximate (compressed) distances only: no full vector is used.
    pub fn search_codes_only(&self, q: &[f32], k: usize, l: usize, w: usize) -> Answer {
        let table = self.pq.table(q);
        let approx = |x: u32| self.pq.adc(&table, &self.codes[x as usize * self.pq.m..(x as usize + 1) * self.pq.m]);
        let ans = self.search(q, l, l, w);
        let mut ids = ans.ids;
        ids.sort_by(|&a, &b| approx(a).total_cmp(&approx(b)));
        ids.truncate(k);
        Answer { ids, stats: ans.stats }
    }

    pub fn pq(&self) -> &Pq {
        &self.pq
    }
}
