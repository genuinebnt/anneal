//! A mini engine for `SELECT ... FROM r JOIN s ON r.k = s.k WHERE r.x BETWEEN x_lo AND x_hi AND r.y BETWEEN y_lo AND y_hi`.
//!
//! Every operator counts what it does into `Counters`. The counts are exact properties of the algorithm and the data, so they do not depend on the
//! machine; what a count costs (a hash probe against a random fetch) does, and that is what calibration learns.
use crate::Rng;
use std::cell::Cell;
use std::collections::HashMap;

pub const DOMAIN: u32 = 1000;

#[derive(Clone, Copy, Debug)]
pub struct RRow {
    pub k: u32,
    pub x: u32,
    pub y: u32,
}

pub struct Db {
    pub r: Vec<RRow>,
    /// S in heap order (not sorted): (k, z)
    pub s: Vec<(u32, u32)>,
    /// index on r.x: (x, row id), sorted
    pub r_x_idx: Vec<(u32, u32)>,
    /// index on s.k: (k, position in `s`), sorted
    pub s_k_idx: Vec<(u32, u32)>,
    /// the key range of r.k; keys at or above `s.len()` have no match
    pub nk: u32,
}

impl Db {
    /// `y` follows `x` closely when `correlation` is near 1 and is independent of it when 0.
    pub fn generate(nr: usize, ns: usize, nk: u32, correlation: f64, seed: u64) -> Db {
        let mut rng = Rng(seed ^ 0x51ED);
        let r: Vec<RRow> = (0..nr)
            .map(|_| {
                let x = rng.below(DOMAIN as usize) as u32;
                let y = if rng.unit() < correlation { (x + rng.below(21) as u32).min(DOMAIN - 1) } else { rng.below(DOMAIN as usize) as u32 };
                RRow { k: rng.below(nk as usize) as u32, x, y }
            })
            .collect();
        // S has keys 0..ns, stored in a shuffled order
        let mut s: Vec<(u32, u32)> = (0..ns as u32).map(|k| (k, rng.below(1000) as u32)).collect();
        for i in (1..s.len()).rev() {
            s.swap(i, rng.below(i + 1));
        }
        let mut r_x_idx: Vec<(u32, u32)> = r.iter().enumerate().map(|(i, row)| (row.x, i as u32)).collect();
        r_x_idx.sort();
        let mut s_k_idx: Vec<(u32, u32)> = s.iter().enumerate().map(|(i, row)| (row.0, i as u32)).collect();
        s_k_idx.sort();
        Db { r, s, r_x_idx, s_k_idx, nk }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Query {
    pub x_lo: u32,
    pub x_hi: u32,
    pub y_lo: u32,
    pub y_hi: u32,
}

impl Query {
    pub fn x_matches(&self, x: u32) -> bool {
        x >= self.x_lo && x < self.x_hi
    }
    pub fn y_matches(&self, y: u32) -> bool {
        y >= self.y_lo && y < self.y_hi
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Access {
    SeqScan,
    IndexScan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Join {
    HashBuildR,
    HashBuildS,
    IndexNL,
    SortMerge,
    NestedLoop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Plan {
    pub access: Access,
    pub join: Join,
}

pub fn all_plans() -> Vec<Plan> {
    let mut v = Vec::new();
    for access in [Access::SeqScan, Access::IndexScan] {
        for join in [Join::HashBuildR, Join::HashBuildS, Join::IndexNL, Join::SortMerge, Join::NestedLoop] {
            v.push(Plan { access, join });
        }
    }
    v
}

pub const FEATURES: usize = 9;
pub const FEATURE_NAMES: [&str; FEATURES] = ["seq_tuples", "index_entries", "heap_fetches", "pred_evals", "hash_build", "hash_probe", "compares", "index_probes", "output"];

/// What an execution did. The cost of a plan is a weighted sum of these.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counters {
    /// tuples read in a sequential scan
    pub seq_tuples: u64,
    /// index entries walked
    pub index_entries: u64,
    /// tuples fetched by position from the heap (random access)
    pub heap_fetches: u64,
    /// predicate evaluations
    pub pred_evals: u64,
    pub hash_build: u64,
    pub hash_probe: u64,
    /// comparisons made by sorts, merges and nested loops
    pub compares: u64,
    /// descents into an index to find one key
    pub index_probes: u64,
    /// result rows produced
    pub output: u64,
}

impl Counters {
    pub fn to_vec(&self) -> [f64; FEATURES] {
        [
            self.seq_tuples as f64,
            self.index_entries as f64,
            self.heap_fetches as f64,
            self.pred_evals as f64,
            self.hash_build as f64,
            self.hash_probe as f64,
            self.compares as f64,
            self.index_probes as f64,
            self.output as f64,
        ]
    }
}

/// Run a plan and return the join result as sorted `(row id of r, z of s)` pairs, with the counters. Sorting makes results comparable across
/// plans; use `run` to time a plan without that extra work.
pub fn execute(db: &Db, plan: &Plan, q: &Query) -> (Vec<(u32, u32)>, Counters) {
    let (mut out, c) = run(db, plan, q);
    out.sort();
    (out, c)
}

/// Run a plan: the result rows in the order the plan produced them, and the counters.
pub fn run(db: &Db, plan: &Plan, q: &Query) -> (Vec<(u32, u32)>, Counters) {
    let mut c = Counters::default();
    // ---- access path on R: the row ids that pass both predicates --------------------------------------------------------------------
    let mut rows: Vec<u32> = Vec::new();
    match plan.access {
        Access::SeqScan => {
            for (i, row) in db.r.iter().enumerate() {
                c.seq_tuples += 1;
                c.pred_evals += 1;
                if q.x_matches(row.x) {
                    c.pred_evals += 1;
                    if q.y_matches(row.y) {
                        rows.push(i as u32);
                    }
                }
            }
        }
        Access::IndexScan => {
            let from = db.r_x_idx.partition_point(|e| e.0 < q.x_lo);
            for e in &db.r_x_idx[from..] {
                if e.0 >= q.x_hi {
                    break;
                }
                c.index_entries += 1;
                c.heap_fetches += 1; // the row is fetched by id to test y and to read k
                c.pred_evals += 1;
                if q.y_matches(db.r[e.1 as usize].y) {
                    rows.push(e.1);
                }
            }
        }
    }
    // ---- join with S ----------------------------------------------------------------------------------------------------------------
    let mut out: Vec<(u32, u32)> = Vec::new();
    match plan.join {
        Join::HashBuildR => {
            let mut h: HashMap<u32, Vec<u32>> = HashMap::new();
            for &i in &rows {
                c.hash_build += 1;
                h.entry(db.r[i as usize].k).or_default().push(i);
            }
            for &(k, z) in &db.s {
                c.seq_tuples += 1;
                c.hash_probe += 1;
                if let Some(v) = h.get(&k) {
                    for &i in v {
                        c.output += 1;
                        out.push((i, z));
                    }
                }
            }
        }
        Join::HashBuildS => {
            let mut h: HashMap<u32, u32> = HashMap::new();
            for &(k, z) in &db.s {
                c.seq_tuples += 1;
                c.hash_build += 1;
                h.insert(k, z);
            }
            for &i in &rows {
                c.hash_probe += 1;
                if let Some(&z) = h.get(&db.r[i as usize].k) {
                    c.output += 1;
                    out.push((i, z));
                }
            }
        }
        Join::IndexNL => {
            for &i in &rows {
                c.index_probes += 1;
                let k = db.r[i as usize].k;
                let at = db.s_k_idx.partition_point(|e| e.0 < k);
                if at < db.s_k_idx.len() && db.s_k_idx[at].0 == k {
                    c.heap_fetches += 1; // fetch the S row
                    c.output += 1;
                    out.push((i, db.s[db.s_k_idx[at].1 as usize].1));
                }
            }
        }
        Join::SortMerge => {
            let cmp = Cell::new(0u64);
            let mut left: Vec<(u32, u32)> = rows.iter().map(|&i| (db.r[i as usize].k, i)).collect();
            left.sort_by(|a, b| {
                cmp.set(cmp.get() + 1);
                a.0.cmp(&b.0)
            });
            let mut right: Vec<(u32, u32)> = db.s.clone();
            c.seq_tuples += db.s.len() as u64;
            right.sort_by(|a, b| {
                cmp.set(cmp.get() + 1);
                a.0.cmp(&b.0)
            });
            let mut c_merge = 0u64;
            let (mut i, mut j) = (0, 0);
            while i < left.len() && j < right.len() {
                c_merge += 1;
                match left[i].0.cmp(&right[j].0) {
                    std::cmp::Ordering::Less => i += 1,
                    std::cmp::Ordering::Greater => j += 1,
                    std::cmp::Ordering::Equal => {
                        // keys in S are unique: one match per left row
                        c.output += 1;
                        out.push((left[i].1, right[j].1));
                        i += 1;
                    }
                }
            }
            c.compares += cmp.get() + c_merge;
        }
        Join::NestedLoop => {
            c.seq_tuples += db.s.len() as u64;
            for &i in &rows {
                let k = db.r[i as usize].k;
                for &(sk, z) in &db.s {
                    c.compares += 1;
                    if sk == k {
                        c.output += 1;
                        out.push((i, z));
                    }
                }
            }
        }
    }
    (out, c)
}

/// True selectivities and cardinalities of a query, by counting.
#[derive(Clone, Copy, Debug)]
pub struct Truth {
    /// rows with x in range
    pub x_rows: usize,
    /// rows passing both predicates
    pub rows: usize,
    /// join output rows
    pub matches: usize,
}

pub fn truth(db: &Db, q: &Query) -> Truth {
    let mut t = Truth { x_rows: 0, rows: 0, matches: 0 };
    for row in &db.r {
        if q.x_matches(row.x) {
            t.x_rows += 1;
            if q.y_matches(row.y) {
                t.rows += 1;
                if (row.k as usize) < db.s.len() {
                    t.matches += 1;
                }
            }
        }
    }
    t
}
