//! The engine's data: table T (40,000 rows) and table U (3,000 rows), columns a, b and c, optional sorted indexes,
//! and statistics (a sorted sample of every column). Creating or dropping an index bumps the table's SCHEMA version;
//! ANALYZE bumps its STATISTICS version. The plan cache watches both.

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix(self.0)
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub(crate) fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub(crate) fn log_uniform(&mut self, lo: f64, hi: f64) -> f64 {
        (lo.ln() + self.unit() * (hi.ln() - lo.ln())).exp()
    }
}

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

pub(crate) const NT: usize = 40_000;
pub(crate) const NU: usize = 3_000;
pub(crate) const T: usize = 0;
pub(crate) const U: usize = 1;
pub(crate) const COLS: [&str; 3] = ["a", "b", "c"];

pub(crate) struct Table {
    pub(crate) col: [Vec<i64>; 3],
    pub(crate) idx: [Option<Vec<(i64, u32)>>; 3],
}

impl Table {
    fn rows(&self) -> usize {
        self.col[0].len()
    }
    fn build_index(&mut self, c: usize) {
        let mut v: Vec<(i64, u32)> = self.col[c]
            .iter()
            .enumerate()
            .map(|(i, &x)| (x, i as u32))
            .collect();
        v.sort();
        self.idx[c] = Some(v);
    }
}

pub(crate) struct Db {
    pub(crate) t: [Table; 2],
    pub(crate) schema_ver: [u64; 2],
    pub(crate) stats_ver: [u64; 2],
    pub(crate) stats: [Stats; 2],
}

/// Statistics = a sorted sample of every column (what a histogram is built from).
#[derive(Clone)]
pub(crate) struct Stats {
    pub(crate) sample: [Vec<i64>; 3],
}

#[derive(Clone, Copy)]
pub(crate) enum Sample {
    Good, // every 8th row: representative
    Bad,  // the first 400 rows only: a biased sample, since `a` grows with the insertion order
}

pub(crate) fn analyze(t: &Table, how: Sample) -> Stats {
    let rows: Vec<usize> = match how {
        Sample::Good => (0..t.rows()).step_by(8).collect(),
        Sample::Bad => (0..400.min(t.rows())).collect(),
    };
    let mut s: [Vec<i64>; 3] = Default::default();
    for (c, sc) in s.iter_mut().enumerate() {
        *sc = rows.iter().map(|&r| t.col[c][r]).collect();
        sc.sort();
    }
    Stats { sample: s }
}

pub(crate) fn gen_db(seed: u64) -> Db {
    let mut r = Rng(seed);
    let t = Table {
        col: [
            (0..NT as i64).map(|i| i / 4).collect(),
            (0..NT).map(|_| r.below(1000) as i64).collect(),
            (0..NT).map(|_| r.below(100) as i64).collect(),
        ],
        idx: [None, None, None],
    };
    let u = Table {
        col: [
            (0..NU).map(|_| r.below(10_000) as i64).collect(),
            (0..NU).map(|_| r.below(1000) as i64).collect(),
            (0..NU).map(|_| r.below(100) as i64).collect(),
        ],
        idx: [None, None, None],
    };
    let mut db = Db {
        stats: [analyze(&t, Sample::Good), analyze(&u, Sample::Good)],
        t: [t, u],
        schema_ver: [0; 2],
        stats_ver: [0; 2],
    };
    db.create_index(T, 0);
    db.create_index(T, 1);
    db
}

impl Db {
    pub(crate) fn create_index(&mut self, t: usize, c: usize) {
        self.t[t].build_index(c);
        self.schema_ver[t] += 1; // schema change: every plan on this table may now have a better (or invalid) access path
    }
    pub(crate) fn drop_index(&mut self, t: usize, c: usize) {
        self.t[t].idx[c] = None;
        self.schema_ver[t] += 1;
    }
    pub(crate) fn analyze(&mut self, t: usize, how: Sample) {
        self.stats[t] = analyze(&self.t[t], how);
        self.stats_ver[t] += 1;
    }
}
