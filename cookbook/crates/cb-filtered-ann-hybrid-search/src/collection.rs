//! The collection: vectors with three attributes (a skewed category, a cluster correlated with the vector, and a price),
//! the predicates over them, and the attribute indexes that resolve a predicate to ids.

use crate::Rng;

pub(crate) const DIM: usize = 32;
const NCAT: usize = 50;
const NCLUSTER: usize = 20;
pub(crate) struct Row {
    cat: usize, // independent of the vector, zipf-skewed (a few huge categories, many tiny)
    cluster: usize, // CORRELATED with the vector (which blob it came from)
    price: u32, // 0..1000 independent
}
pub(crate) struct Collection {
    vecs: Vec<f32>,
    pub(crate) rows: Vec<Row>,
    centres: Vec<f32>,
}

impl Collection {
    pub(crate) fn vec(&self, i: usize) -> &[f32] {
        &self.vecs[i * DIM..(i + 1) * DIM]
    }
    pub(crate) fn n(&self) -> usize {
        self.rows.len()
    }
    pub(crate) fn make(n: usize, rng: &mut Rng) -> Self {
        let centres: Vec<f32> = (0..NCLUSTER * DIM).map(|_| rng.gauss() * 2.0).collect();
        let (mut vecs, mut rows) = (Vec::with_capacity(n * DIM), Vec::with_capacity(n));
        for _ in 0..n {
            let cluster = rng.below(NCLUSTER);
            vecs.extend((0..DIM).map(|d| centres[cluster * DIM + d] + rng.gauss() * 0.9));
            let cat = ((NCAT as f64).powf(rng.unit()) - 1.0) as usize % NCAT; // log-uniform: many ids near 0
            rows.push(Row {
                cat,
                cluster,
                price: rng.below(1000) as u32,
            });
        }
        Collection {
            vecs,
            rows,
            centres,
        }
    }
    pub(crate) fn query_vec(&self, rng: &mut Rng) -> Vec<f32> {
        let c = rng.below(NCLUSTER);
        (0..DIM)
            .map(|d| self.centres[c * DIM + d] + rng.gauss() * 0.9)
            .collect()
    }
}

// ---------- predicates and the attribute indexes ----------
#[derive(Clone, Debug)]
pub(crate) enum Filter {
    CatEq(usize),
    PriceRange(u32, u32), // inclusive
    /// Sorted, each cluster once. Build it with [`Filter::cluster_in`]: a repeated cluster would make `resolve` list its
    /// rows twice and `estimate` count them twice.
    ClusterIn(Vec<usize>),
    And(Box<Filter>, Box<Filter>),
}

impl Filter {
    /// The one way to build a `ClusterIn`: sorts the clusters and drops repeats, so `resolve`, `estimate` and
    /// `Graph::entries_for` all see each cluster once.
    pub(crate) fn cluster_in(mut clusters: Vec<usize>) -> Filter {
        clusters.sort_unstable();
        clusters.dedup();
        Filter::ClusterIn(clusters)
    }
    pub(crate) fn matches(&self, r: &Row) -> bool {
        match self {
            Filter::CatEq(c) => r.cat == *c,
            Filter::PriceRange(lo, hi) => (*lo..=*hi).contains(&r.price),
            Filter::ClusterIn(s) => s.contains(&r.cluster),
            Filter::And(a, b) => a.matches(r) && b.matches(r),
        }
    }
}
pub(crate) struct AttrIndex {
    pub(crate) by_cat: Vec<Vec<usize>>,
    pub(crate) by_cluster: Vec<Vec<usize>>,
    by_price: Vec<(u32, usize)>, // sorted by (price, id): range = two binary searches
}

impl AttrIndex {
    pub(crate) fn build(c: &Collection) -> Self {
        let mut by_cat = vec![vec![]; NCAT];
        let mut by_cluster = vec![vec![]; NCLUSTER];
        for (i, r) in c.rows.iter().enumerate() {
            by_cat[r.cat].push(i);
            by_cluster[r.cluster].push(i);
        }
        let mut by_price: Vec<(u32, usize)> = c
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.price, i))
            .collect();
        by_price.sort();
        AttrIndex {
            by_cat,
            by_cluster,
            by_price,
        }
    }
    fn range(&self, lo: u32, hi: u32) -> &[(u32, usize)] {
        let a = self.by_price.partition_point(|p| p.0 < lo);
        let b = self.by_price.partition_point(|p| p.0 <= hi);
        &self.by_price[a..b.max(a)]
    }
    /// Estimated number of matches (exact for single predicates, independence assumption for AND).
    fn estimate(&self, f: &Filter, n: usize) -> f64 {
        match f {
            Filter::CatEq(c) => self.by_cat[*c].len() as f64,
            Filter::PriceRange(lo, hi) => self.range(*lo, *hi).len() as f64,
            Filter::ClusterIn(s) => {
                s.iter().map(|c| self.by_cluster[*c].len()).sum::<usize>() as f64
            }
            Filter::And(a, b) => self.estimate(a, n) * self.estimate(b, n) / n as f64,
        }
    }
    /// Resolve to ids: materialise the smallest side, test the other side per row.
    pub(crate) fn resolve(&self, c: &Collection, f: &Filter) -> Vec<usize> {
        match f {
            Filter::CatEq(x) => self.by_cat[*x].clone(),
            Filter::PriceRange(lo, hi) => self.range(*lo, *hi).iter().map(|p| p.1).collect(),
            Filter::ClusterIn(s) => s
                .iter()
                .flat_map(|x| self.by_cluster[*x].iter().copied())
                .collect(),
            Filter::And(a, b) => {
                let (small, other) = if self.estimate(a, c.n()) <= self.estimate(b, c.n()) {
                    (a, b)
                } else {
                    (b, a)
                };
                self.resolve(c, small)
                    .into_iter()
                    .filter(|&i| other.matches(&c.rows[i]))
                    .collect()
            }
        }
    }
}
pub(crate) fn random_filter(rng: &mut Rng) -> Filter {
    let price = |rng: &mut Rng| {
        let width = (1000.0 * 10f64.powf(-3.0 * rng.unit())).max(1.0) as u32; // widths from 1 to 1000: selectivity 0.1%..100%
        let lo = rng.below(1000 - width as usize + 1) as u32;
        Filter::PriceRange(lo, lo + width - 1)
    };
    match rng.below(5) {
        0 => Filter::CatEq(((NCAT as f64).powf(rng.unit()) - 1.0) as usize % NCAT),
        1 => price(rng),
        2 => Filter::cluster_in((0..1 + rng.below(4)).map(|_| rng.below(NCLUSTER)).collect()),
        3 => Filter::And(Box::new(Filter::CatEq(rng.below(8))), Box::new(price(rng))),
        _ => Filter::And(
            Box::new(Filter::cluster_in(vec![
                rng.below(NCLUSTER),
                rng.below(NCLUSTER),
            ])),
            Box::new(price(rng)),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_indexes_resolve_every_predicate_to_exactly_the_matching_rows() {
        let mut rng = Rng(7);
        let c = Collection::make(2000, &mut rng);
        let ix = AttrIndex::build(&c);
        for _ in 0..200 {
            let f = random_filter(&mut rng);
            let mut got = ix.resolve(&c, &f);
            got.sort_unstable();
            let want: Vec<usize> = (0..c.n()).filter(|&i| f.matches(&c.rows[i])).collect();
            assert_eq!(got, want, "{f:?}");
        }
    }

    #[test]
    fn a_repeated_cluster_resolves_to_each_id_once() {
        let mut rng = Rng(5);
        let c = Collection::make(1000, &mut rng);
        let ix = AttrIndex::build(&c);
        let f = Filter::cluster_in(vec![4, 9, 4, 4]);
        assert!(matches!(&f, Filter::ClusterIn(s) if *s == [4, 9]), "{f:?}");
        let mut got = ix.resolve(&c, &f);
        let n = got.len();
        got.sort_unstable();
        got.dedup();
        assert_eq!(got.len(), n, "an id came back twice");
        let want = ix.by_cluster[4].len() + ix.by_cluster[9].len();
        assert_eq!(n, want);
        assert_eq!(
            ix.estimate(&f, c.n()),
            want as f64,
            "the estimate counts each cluster once"
        );
    }

    #[test]
    fn a_price_range_includes_both_ends() {
        let mut rng = Rng(3);
        let c = Collection::make(500, &mut rng);
        let ix = AttrIndex::build(&c);
        let p = c.rows[0].price;
        assert!(ix.range(p, p).iter().any(|&(_, i)| i == 0));
        assert!(
            ix.range(p + 1, p).is_empty(),
            "an empty range returns nothing"
        );
    }
}
