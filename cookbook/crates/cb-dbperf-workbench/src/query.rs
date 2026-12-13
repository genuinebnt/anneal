//! The query in four versions and the oracle. Every version returns `Vec<(region, sum)>` sorted by region, omitting
//! regions with no rows.

use crate::data::*;
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

pub type Out = Vec<(u8, u64)>;

/// Nanoseconds spent in each stage. A fused version cannot split them and reports everything under `fused`.
#[derive(Default, Debug, Clone, Copy)]
pub struct Stages {
    pub filter: f64,
    pub join: f64,
    pub aggregate: f64,
    pub fused: f64,
}

impl Stages {
    pub fn total(&self) -> f64 {
        self.filter + self.join + self.aggregate + self.fused
    }
}

pub fn oracle(o: &Orders, c: &Customers, lo: u32, hi: u32) -> Out {
    let region: BTreeMap<u32, u8> = c.rows.iter().cloned().collect();
    let mut sums: BTreeMap<u8, u64> = BTreeMap::new();
    for i in 0..o.cust.len() {
        if o.day[i] >= lo && o.day[i] < hi {
            if let Some(&r) = region.get(&o.cust[i]) {
                *sums.entry(r).or_default() += o.qty[i] as u64 * o.price[i] as u64;
            }
        }
    }
    sums.into_iter().collect()
}

/// V0: row structs, `std` hash maps with SipHash. The version a first draft looks like.
pub fn v0_rows_std(o: &Orders, c: &Customers, lo: u32, hi: u32) -> (Out, Stages) {
    let mut st = Stages::default();
    let t = Instant::now();
    let kept: Vec<&OrderRow> = o.rows.iter().filter(|r| r.day >= lo && r.day < hi).collect();
    st.filter = t.elapsed().as_nanos() as f64;

    let t = Instant::now();
    let map: HashMap<u32, u8> = c.rows.iter().cloned().collect();
    let joined: Vec<(u8, u64)> = kept
        .iter()
        .filter_map(|r| map.get(&r.cust).map(|&reg| (reg, r.qty as u64 * r.price as u64)))
        .collect();
    st.join = t.elapsed().as_nanos() as f64;

    let t = Instant::now();
    let mut sums: HashMap<u8, u64> = HashMap::new();
    for (reg, v) in joined {
        *sums.entry(reg).or_default() += v;
    }
    let mut out: Out = sums.into_iter().collect();
    out.sort();
    st.aggregate = t.elapsed().as_nanos() as f64;
    (out, st)
}

/// V1: columns and a selection vector. The filter reads only the `day` column (4 bytes a row, not 64).
pub fn v1_columns(o: &Orders, c: &Customers, lo: u32, hi: u32) -> (Out, Stages) {
    let mut st = Stages::default();
    let t = Instant::now();
    let mut sel: Vec<u32> = Vec::with_capacity(o.day.len() / 4);
    for (i, &d) in o.day.iter().enumerate() {
        // Branch-free append: write, then advance by the predicate. The 50 percent case would mispredict a branch.
        if sel.len() == sel.capacity() {
            sel.reserve(1024);
        }
        let keep = (d >= lo) & (d < hi);
        let n = sel.len();
        unsafe {
            *sel.as_mut_ptr().add(n) = i as u32;
            sel.set_len(n + keep as usize);
        }
    }
    st.filter = t.elapsed().as_nanos() as f64;

    let t = Instant::now();
    let map: HashMap<u32, u8> = c.rows.iter().cloned().collect();
    let mut regs: Vec<u8> = Vec::with_capacity(sel.len());
    let mut vals: Vec<u64> = Vec::with_capacity(sel.len());
    for &i in &sel {
        let i = i as usize;
        if let Some(&r) = map.get(&o.cust[i]) {
            regs.push(r);
            vals.push(o.qty[i] as u64 * o.price[i] as u64);
        }
    }
    st.join = t.elapsed().as_nanos() as f64;

    let t = Instant::now();
    let out = aggregate_array(&regs, &vals);
    st.aggregate = t.elapsed().as_nanos() as f64;
    (out, st)
}

/// The aggregate stage of v1 and v2: group by region in a small array.
pub fn aggregate_array(regs: &[u8], vals: &[u64]) -> Out {
    let mut sums = [0u64; REGIONS];
    let mut seen = [false; REGIONS];
    for (&r, &v) in regs.iter().zip(vals) {
        sums[r as usize] += v;
        seen[r as usize] = true;
    }
    (0..REGIONS).filter(|&r| seen[r]).map(|r| (r as u8, sums[r])).collect()
}

/// A flat open-addressing table from customer id to region: one array of `(key, value)` pairs, a multiply hash, linear
/// probing, load factor at most one half. Key 0 means empty (ids start at 11).
pub struct Flat {
    slots: Vec<(u32, u8)>,
    mask: usize,
}

impl Flat {
    pub fn build(rows: &[(u32, u8)]) -> Flat {
        let cap = (rows.len() * 2).next_power_of_two().max(16);
        let mut f = Flat { slots: vec![(0, 0); cap], mask: cap - 1 };
        for &(k, v) in rows {
            assert!(k != 0);
            let mut i = Self::hash(k) & f.mask;
            while f.slots[i].0 != 0 {
                i = (i + 1) & f.mask;
            }
            f.slots[i] = (k, v);
        }
        f
    }
    #[inline(always)]
    fn hash(k: u32) -> usize {
        (k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) as usize >> 20
    }
    #[inline(always)]
    pub fn get(&self, k: u32) -> Option<u8> {
        if k == 0 {
            return None; // 0 marks an empty slot, so it can never be a stored key
        }
        let mut i = Self::hash(k) & self.mask;
        loop {
            let (key, v) = self.slots[i];
            if key == k {
                return Some(v);
            }
            if key == 0 {
                return None;
            }
            i = (i + 1) & self.mask;
        }
    }
}

/// V2: V1 with the join probing a flat table in place of `std::HashMap` (SipHash, a general-purpose layout).
pub fn v2_flat_join(o: &Orders, c: &Customers, lo: u32, hi: u32) -> (Out, Stages) {
    let (_, mut st) = (0, Stages::default());
    let t = Instant::now();
    let sel = select_day(o, lo, hi);
    st.filter = t.elapsed().as_nanos() as f64;

    let t = Instant::now();
    let flat = Flat::build(&c.rows);
    let (regs, vals) = probe_flat(o, &flat, &sel);
    st.join = t.elapsed().as_nanos() as f64;

    let t = Instant::now();
    let out = aggregate_array(&regs, &vals);
    st.aggregate = t.elapsed().as_nanos() as f64;
    (out, st)
}

/// The filter stage of v2: the positions of the orders in `lo..hi`.
pub fn select_day(o: &Orders, lo: u32, hi: u32) -> Vec<u32> {
    let mut sel: Vec<u32> = Vec::with_capacity(o.day.len() / 4);
    for (i, &d) in o.day.iter().enumerate() {
        if d >= lo && d < hi {
            sel.push(i as u32);
        }
    }
    sel
}

/// The join stage of v2: for each selected order whose customer exists, its region and its amount.
pub fn probe_flat(o: &Orders, flat: &Flat, sel: &[u32]) -> (Vec<u8>, Vec<u64>) {
    let mut regs = Vec::with_capacity(sel.len());
    let mut vals = Vec::with_capacity(sel.len());
    for &i in sel {
        let i = i as usize;
        if let Some(r) = flat.get(o.cust[i]) {
            regs.push(r);
            vals.push(o.qty[i] as u64 * o.price[i] as u64);
        }
    }
    (regs, vals)
}

/// V3: one fused loop: filter, probe and accumulate per row, with no intermediate vectors.
pub fn v3_fused(o: &Orders, c: &Customers, lo: u32, hi: u32) -> (Out, Stages) {
    let t = Instant::now();
    let flat = Flat::build(&c.rows);
    let mut sums = [0u64; REGIONS];
    let mut seen = [false; REGIONS];
    for i in 0..o.day.len() {
        let d = o.day[i];
        if d >= lo && d < hi {
            if let Some(r) = flat.get(o.cust[i]) {
                sums[r as usize] += o.qty[i] as u64 * o.price[i] as u64;
                seen[r as usize] = true;
            }
        }
    }
    let out = (0..REGIONS).filter(|&r| seen[r]).map(|r| (r as u8, sums[r])).collect();
    (out, Stages { fused: t.elapsed().as_nanos() as f64, ..Default::default() })
}

pub type Variant = fn(&Orders, &Customers, u32, u32) -> (Out, Stages);

pub const VARIANTS: [(&str, Variant); 4] =
    [("v0 rows + std maps", v0_rows_std), ("v1 columns + selection vector", v1_columns), ("v2 flat hash join", v2_flat_join), ("v3 fused loop", v3_fused)];
