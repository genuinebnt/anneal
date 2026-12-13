//! YCSB: key generators, the six core workloads, a verifying runner, and two toy stores.

use perf_measure::histogram::Histogram;
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

pub struct Rng(pub u64);
impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// A float in [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n.max(1)
    }
}

pub fn fnv64(mut x: u64) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for _ in 0..8 {
        h ^= x & 0xff;
        h = h.wrapping_mul(0x100000001b3);
        x >>= 8;
    }
    h
}

/// YCSB's ZipfianGenerator: item i (0-based) is drawn with probability proportional to 1 / (i+1)^theta, by Gray et al.'s closed form,
/// so a draw is O(1). `theta` is 0.99 in every YCSB workload that uses it.
#[derive(Clone)]
pub struct Zipf {
    pub items: u64,
    pub theta: f64,
    zetan: f64,
    zeta2: f64,
    alpha: f64,
    eta: f64,
}

fn zeta_range(from: u64, to: u64, theta: f64) -> f64 {
    (from + 1..=to).map(|i| 1.0 / (i as f64).powf(theta)).sum()
}

impl Zipf {
    pub fn new(items: u64, theta: f64) -> Zipf {
        let zeta2 = zeta_range(0, 2, theta);
        let mut z = Zipf { items, theta, zetan: zeta_range(0, items, theta), zeta2, alpha: 1.0 / (1.0 - theta), eta: 0.0 };
        z.eta = z.eta_for(items);
        z
    }
    fn eta_for(&self, n: u64) -> f64 {
        (1.0 - (2.0 / n as f64).powf(1.0 - self.theta)) / (1.0 - self.zeta2 / self.zetan)
    }
    /// More items exist (the "latest" workloads insert as they go): extend the sum instead of recomputing it.
    pub fn grow(&mut self, items: u64) {
        if items > self.items {
            self.zetan += zeta_range(self.items, items, self.theta);
            self.items = items;
            self.eta = self.eta_for(items);
        }
    }
    /// The probability of item `i`, which a test compares with the observed frequency.
    pub fn probability(&self, i: u64) -> f64 {
        1.0 / ((i + 1) as f64).powf(self.theta) / self.zetan
    }
    pub fn next(&self, r: &mut Rng) -> u64 {
        let u = r.unit();
        let uz = u * self.zetan;
        if uz < 1.0 {
            return 0;
        }
        if uz < 1.0 + 0.5f64.powf(self.theta) {
            return 1;
        }
        ((self.items as f64) * (self.eta * u - self.eta + 1.0).powf(self.alpha)) as u64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dist {
    Uniform,
    /// Zipfian over the key order: the hot keys are the lowest ones, so they sit next to each other.
    Zipfian,
    /// Zipfian, then each rank is hashed to a key: equally skewed, but the hot keys are spread over the key space.
    Scrambled,
    /// The newest keys are the hottest: key = (newest) - zipfian rank.
    Latest,
    /// 80% of operations go to 20% of the keys.
    Hotspot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Read(u64),
    Update(u64),
    Insert(u64),
    Scan(u64, u32),
    ReadModifyWrite(u64),
}

#[derive(Clone, Copy, Debug)]
pub struct Mix {
    pub read: f64,
    pub update: f64,
    pub insert: f64,
    pub scan: f64,
    pub rmw: f64,
    pub dist: Dist,
}

/// The six core workloads from the YCSB paper and repository.
pub fn core_workload(name: char) -> Mix {
    let m = |read, update, insert, scan, rmw, dist| Mix { read, update, insert, scan, rmw, dist };
    match name {
        'A' => m(0.5, 0.5, 0.0, 0.0, 0.0, Dist::Scrambled), // update heavy: a session store
        'B' => m(0.95, 0.05, 0.0, 0.0, 0.0, Dist::Scrambled), // read mostly: photo tagging
        'C' => m(1.0, 0.0, 0.0, 0.0, 0.0, Dist::Scrambled), // read only: a profile cache
        'D' => m(0.95, 0.0, 0.05, 0.0, 0.0, Dist::Latest), // read latest: status updates
        'E' => m(0.0, 0.0, 0.05, 0.95, 0.0, Dist::Scrambled), // short ranges: threaded conversations
        'F' => m(0.5, 0.0, 0.0, 0.0, 0.5, Dist::Scrambled), // read-modify-write: a user record
        _ => panic!("no such core workload"),
    }
}

/// An endless stream of operations over a key space that starts with `records` keys (0 to records-1).
pub struct Workload {
    pub mix: Mix,
    rng: Rng,
    zipf: Zipf,
    /// Keys inserted so far, including the loaded ones: the next insert uses this as its key.
    pub count: u64,
    pub max_scan: u32,
}

impl Workload {
    pub fn new(mix: Mix, records: u64, seed: u64) -> Workload {
        Workload { mix, rng: Rng(seed | 1), zipf: Zipf::new(records.max(2), 0.99), count: records, max_scan: 100 }
    }

    fn key(&mut self) -> u64 {
        let n = self.count;
        match self.mix.dist {
            Dist::Uniform => self.rng.below(n),
            Dist::Zipfian => self.zipf.next(&mut self.rng).min(n - 1),
            Dist::Scrambled => fnv64(self.zipf.next(&mut self.rng)) % n,
            Dist::Latest => {
                self.zipf.grow(n);
                n - 1 - self.zipf.next(&mut self.rng).min(n - 1)
            }
            Dist::Hotspot => {
                let hot = (n / 5).max(1);
                if self.rng.unit() < 0.8 { self.rng.below(hot) } else { hot + self.rng.below((n - hot).max(1)) }
            }
        }
    }

    pub fn next_op(&mut self) -> Op {
        let u = self.rng.unit();
        let m = self.mix;
        if u < m.read {
            Op::Read(self.key())
        } else if u < m.read + m.update {
            Op::Update(self.key())
        } else if u < m.read + m.update + m.insert {
            self.count += 1;
            Op::Insert(self.count - 1)
        } else if u < m.read + m.update + m.insert + m.scan {
            let k = self.key();
            Op::Scan(k, 1 + self.rng.below(self.max_scan as u64) as u32)
        } else {
            Op::ReadModifyWrite(self.key())
        }
    }
}

/// A 100-byte value that says which key it belongs to and which version it is, with the rest derived from both. A store that
/// returns the wrong key's value, a stale version, or damaged bytes is caught by `check_value`.
pub fn make_value(key: u64, version: u64) -> Vec<u8> {
    let mut v = Vec::with_capacity(100);
    v.extend_from_slice(&key.to_le_bytes());
    v.extend_from_slice(&version.to_le_bytes());
    let mut h = fnv64(key ^ version.rotate_left(32));
    while v.len() < 100 {
        v.push(h as u8);
        h = fnv64(h);
    }
    v
}

/// The version the value carries, if it is a well-formed value for `key`.
pub fn check_value(key: u64, v: &[u8]) -> Option<u64> {
    if v.len() != 100 {
        return None;
    }
    let version = u64::from_le_bytes(v[8..16].try_into().unwrap());
    (u64::from_le_bytes(v[..8].try_into().unwrap()) == key && make_value(key, version) == v).then_some(version)
}

pub trait Store {
    fn insert(&mut self, key: u64, value: Vec<u8>);
    fn update(&mut self, key: u64, value: Vec<u8>) -> bool;
    fn read(&mut self, key: u64) -> Option<Vec<u8>>;
    /// The first `len` keys at or after `start`, in order. `None` if this store has no ordered scan.
    fn scan(&mut self, start: u64, len: u32) -> Option<Vec<u64>>;
}

#[derive(Default)]
pub struct BTreeStore(pub BTreeMap<u64, Vec<u8>>);
impl Store for BTreeStore {
    fn insert(&mut self, k: u64, v: Vec<u8>) {
        self.0.insert(k, v);
    }
    fn update(&mut self, k: u64, v: Vec<u8>) -> bool {
        self.0.get_mut(&k).map(|s| *s = v).is_some()
    }
    fn read(&mut self, k: u64) -> Option<Vec<u8>> {
        self.0.get(&k).cloned()
    }
    fn scan(&mut self, start: u64, len: u32) -> Option<Vec<u64>> {
        Some(self.0.range(start..).take(len as usize).map(|(k, _)| *k).collect())
    }
}

#[derive(Default)]
pub struct HashStore(pub HashMap<u64, Vec<u8>>);
impl Store for HashStore {
    fn insert(&mut self, k: u64, v: Vec<u8>) {
        self.0.insert(k, v);
    }
    fn update(&mut self, k: u64, v: Vec<u8>) -> bool {
        self.0.get_mut(&k).map(|s| *s = v).is_some()
    }
    fn read(&mut self, k: u64) -> Option<Vec<u8>> {
        self.0.get(&k).cloned()
    }
    fn scan(&mut self, _: u64, _: u32) -> Option<Vec<u64>> {
        None
    }
}

#[derive(Default)]
pub struct Report {
    pub ops: u64,
    pub seconds: f64,
    pub read: Histogram,
    pub write: Histogram,
    pub scan: Histogram,
    pub verified: u64,
    /// Reads that returned nothing, a wrong key, damaged bytes, or an older version than the last write.
    pub wrong: u64,
    pub unsupported: u64,
}

impl Report {
    pub fn throughput(&self) -> f64 {
        self.ops as f64 / self.seconds
    }
}

pub fn load(store: &mut impl Store, records: u64) {
    for k in 0..records {
        store.insert(k, make_value(k, 0));
    }
}

/// Run `ops` operations from `wl` against a store already holding `records` keys, one at a time (closed loop), timing each and
/// checking every read and scan against a model of what the store should hold.
pub fn run(store: &mut impl Store, wl: &mut Workload, records: u64, ops: u64) -> Report {
    let mut version: Vec<u64> = vec![0; records as usize];
    let mut rep = Report::default();
    let t0 = Instant::now();
    for _ in 0..ops {
        let op = wl.next_op();
        let t = Instant::now();
        match op {
            Op::Read(k) => {
                let got = store.read(k);
                rep.read.record(t.elapsed().as_nanos() as u64);
                match got.and_then(|v| check_value(k, &v)) {
                    Some(v) if v == version[k as usize] => rep.verified += 1,
                    _ => rep.wrong += 1,
                }
            }
            Op::Update(k) => {
                version[k as usize] += 1;
                let ok = store.update(k, make_value(k, version[k as usize]));
                rep.write.record(t.elapsed().as_nanos() as u64);
                if !ok {
                    rep.wrong += 1;
                }
            }
            Op::Insert(k) => {
                version.push(0);
                store.insert(k, make_value(k, 0));
                rep.write.record(t.elapsed().as_nanos() as u64);
            }
            Op::ReadModifyWrite(k) => {
                let got = store.read(k);
                version[k as usize] += 1;
                let ok = store.update(k, make_value(k, version[k as usize]));
                rep.write.record(t.elapsed().as_nanos() as u64);
                if !ok || got.and_then(|v| check_value(k, &v)) != Some(version[k as usize] - 1) {
                    rep.wrong += 1;
                } else {
                    rep.verified += 1;
                }
            }
            Op::Scan(k, len) => match store.scan(k, len) {
                None => rep.unsupported += 1,
                Some(keys) => {
                    rep.scan.record(t.elapsed().as_nanos() as u64);
                    let want = len.min((wl.count - k) as u32) as usize;
                    // The keys must be consecutive: the model has every key from 0 to count-1, none missing.
                    if keys.len() == want && keys.iter().enumerate().all(|(i, &x)| x == k + i as u64) {
                        rep.verified += 1;
                    } else {
                        rep.wrong += 1;
                    }
                }
            },
        }
        rep.ops += 1;
    }
    rep.seconds = t0.elapsed().as_secs_f64();
    rep
}

/// The fraction of the accesses in `keys` that find their key in an LRU cache of `capacity` entries.
pub fn lru_hit_rate(capacity: usize, keys: impl Iterator<Item = u64>) -> f64 {
    let mut tick_of: HashMap<u64, u64> = HashMap::new();
    let mut by_tick: BTreeMap<u64, u64> = BTreeMap::new();
    let (mut hits, mut total, mut tick) = (0u64, 0u64, 0u64);
    for k in keys {
        total += 1;
        tick += 1;
        if let Some(old) = tick_of.insert(k, tick) {
            hits += 1;
            by_tick.remove(&old);
        } else if tick_of.len() > capacity {
            let (&oldest, &victim) = by_tick.iter().next().unwrap();
            by_tick.remove(&oldest);
            tick_of.remove(&victim);
        }
        by_tick.insert(tick, k);
    }
    hits as f64 / total as f64
}
