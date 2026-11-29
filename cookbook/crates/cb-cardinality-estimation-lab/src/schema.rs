//! The schema and the data. Six tables of an IMDB-like schema, stored column-major (`db.t[table][column][row]`), with
//! the skew and correlations that break textbook estimators. Join keys are dense ids, so a PK lookup is an array index.

use crate::Rng;

/// A Zipf(s) sampler over the ranks 0..n, by binary search in its CDF. Rank 0 is the most popular.
struct Zipf(Vec<f64>);
impl Zipf {
    fn new(n: usize, s: f64) -> Self {
        let mut acc = 0.0;
        let mut cdf: Vec<f64> = (1..=n)
            .map(|k| {
                acc += 1.0 / (k as f64).powf(s);
                acc
            })
            .collect();
        cdf.iter_mut().for_each(|c| *c /= acc);
        Zipf(cdf)
    }
    fn sample(&self, r: &mut Rng) -> i64 {
        let u = r.unit();
        self.0.partition_point(|&c| c < u).min(self.0.len() - 1) as i64
    }
}

pub(crate) const TITLE: usize = 0;
pub(crate) const PERSON: usize = 1;
pub(crate) const CAST: usize = 2;
pub(crate) const COMPANY: usize = 3;
pub(crate) const MCOMP: usize = 4;
pub(crate) const MKEY: usize = 5;
pub(crate) const NT: usize = 6;
pub(crate) const TNAMES: [&str; NT] = [
    "title",
    "person",
    "cast_info",
    "company",
    "movie_company",
    "movie_keyword",
];

/// (child table, fk column, parent table, pk column): every join in the workload is one of these FK/PK equi-joins.
pub(crate) const EDGES: [(usize, usize, usize, usize); 5] = [
    (CAST, 0, TITLE, 0),
    (CAST, 1, PERSON, 0),
    (MCOMP, 0, TITLE, 0),
    (MCOMP, 1, COMPANY, 0),
    (MKEY, 0, TITLE, 0),
];
/// Columns that queries may filter on: (table, column). title(id,kind,year,genre) person(id,gender,birth) cast(movie,person,role)
/// company(id,country) movie_company(movie,company,ctype) movie_keyword(movie,kw)
pub(crate) const FCOLS: [(usize, usize); 9] = [
    (TITLE, 1),
    (TITLE, 2),
    (TITLE, 3),
    (PERSON, 1),
    (PERSON, 2),
    (CAST, 2),
    (COMPANY, 1),
    (MCOMP, 2),
    (MKEY, 1),
];

pub(crate) struct Db {
    pub(crate) t: Vec<Vec<Vec<i64>>>,
}

impl Db {
    pub(crate) fn rows(&self, t: usize) -> usize {
        self.t[t][0].len()
    }
}

pub(crate) fn gen_db(seed: u64) -> Db {
    let mut r = Rng(seed);
    let (nt, np, nc, ncast, nmc, nmk) = (
        3000usize,
        3000usize,
        300usize,
        20_000usize,
        8000usize,
        12_000usize,
    );
    let zt = Zipf::new(nt, 0.9); // popularity of titles: low id = blockbuster
    let zkind = Zipf::new(7, 0.8);
    // title: kind correlates with popularity (hot titles are kind 0) and genre correlates with kind.
    let (mut kind, mut year, mut genre) = (vec![], vec![], vec![]);
    for id in 0..nt {
        let k = if id < 150 && r.chance(0.7) {
            0
        } else {
            zkind.sample(&mut r)
        };
        kind.push(k);
        year.push(1950 + (70.0 * r.unit().sqrt()) as i64); // recent years more frequent
        genre.push(if r.chance(0.85) {
            (k * 3 + r.below(2) as i64) % 20
        } else {
            r.below(20) as i64
        });
    }
    let title = vec![(0..nt as i64).collect(), kind, year, genre];
    let gender: Vec<i64> = (0..np).map(|_| r.below(2) as i64).collect();
    let person = vec![
        (0..np as i64).collect(),
        gender.clone(),
        (0..np).map(|_| 1900 + r.below(100) as i64).collect(),
    ];
    let zp = Zipf::new(np, 0.7);
    let (mut c0, mut c1, mut c2) = (vec![], vec![], vec![]);
    for _ in 0..ncast {
        let p = zp.sample(&mut r);
        c0.push(zt.sample(&mut r));
        c1.push(p);
        // role depends on the gender of the person it joins to: a correlation that spans the cast-person join.
        c2.push(if r.chance(0.9) {
            gender[p as usize] * 6 + r.below(6) as i64
        } else {
            r.below(12) as i64
        });
    }
    let zc = Zipf::new(30, 1.0);
    let company = vec![
        (0..nc as i64).collect(),
        (0..nc).map(|_| zc.sample(&mut r)).collect(),
    ];
    let zco = Zipf::new(nc, 0.9);
    let mcomp = vec![
        (0..nmc).map(|_| zt.sample(&mut r)).collect(),
        (0..nmc).map(|_| zco.sample(&mut r)).collect(),
        (0..nmc).map(|_| r.below(4) as i64).collect(),
    ];
    let zk = Zipf::new(800, 1.0);
    let mkey = vec![
        (0..nmk).map(|_| zt.sample(&mut r)).collect(),
        (0..nmk).map(|_| zk.sample(&mut r)).collect(),
    ];
    Db {
        t: vec![title, person, vec![c0, c1, c2], company, mcomp, mkey],
    }
}

/// The tables outside `mask` that join to a table inside it.
pub(crate) fn neighbours(mask: u32) -> Vec<usize> {
    (0..NT)
        .filter(|&t| mask >> t & 1 == 0)
        .filter(|&t| {
            EDGES.iter().any(|&(c, _, p, _)| {
                (c == t && mask >> p & 1 == 1) || (p == t && mask >> c & 1 == 1)
            })
        })
        .collect()
}
