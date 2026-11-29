//! The main experiment: three datasets of 6000 vectors, each swept over brute force, IVF-lite and HNSW-lite, then the
//! cost of reaching recall 0.95 on each.

use std::time::Instant;

use crate::Rng;
use crate::data::{Mat, clusters, manifold, uniform};
use crate::difficulty::difficulty;
use crate::harness::{Measurement, cost_at, ground_truth, print_table, sweep};
use crate::hnsw::HnswLite;
use crate::index::{AnnIndex, Brute, IvfLite};

pub(crate) const K: usize = 10;
pub(crate) struct Report {
    name: &'static str,
    lid: f64,
    ms: Vec<Measurement>,
}
fn run_dataset(name: &'static str, all: Mat, n: usize, rng: &mut Rng) -> Report {
    let (data, queries) = all.split(n);
    let truth = ground_truth(&data, &queries, K);
    let (rc, spread, lid) = difficulty(&data, &queries, 100);
    println!(
        "\n=== {name}: n={} dim={} queries={} k={K} ===",
        data.n, data.dim, queries.n
    );
    println!(
        "  difficulty: relative contrast {rc:.2}, (dmax-dmin)/dmin {spread:.2}, LID(k=100) {lid:.1}"
    );
    let mut build = vec![];
    let mut indexes: Vec<Box<dyn AnnIndex>> = vec![Box::new(Brute)];
    let t = Instant::now();
    indexes.push(Box::new(IvfLite::build(&data, 64, 8, rng)));
    build.push(("ivf-lite", t.elapsed().as_secs_f64()));
    let t = Instant::now();
    indexes.push(Box::new(HnswLite::build(&data, 12, 80, rng)));
    build.push(("hnsw-lite", t.elapsed().as_secs_f64()));
    for ((nm, secs), ix) in build.iter().zip(indexes.iter().skip(1)) {
        println!(
            "  build {nm:<10} {secs:>6.2}s*   index memory {:>7.1} KiB on top of {:.1} KiB of vectors",
            ix.extra_bytes() as f64 / 1024.0,
            data.v.len() as f64 * 4.0 / 1024.0
        );
    }
    let ms: Vec<Measurement> = indexes
        .iter()
        .flat_map(|ix| sweep(ix.as_ref(), &data, &queries, &truth, K))
        .collect();
    print_table(&ms);

    let brute = &ms[0];
    assert_eq!(
        (
            brute.index,
            brute.id_recall,
            brute.dist_recall,
            brute.ratio,
            brute.missing
        ),
        ("brute", 1.0, 1.0, 1.0, 0),
        "brute force must be exact"
    );
    assert_eq!(brute.dist_comps, n as f64);
    for m in &ms {
        assert!(m.dist_recall + 1e-12 >= m.id_recall && m.ratio >= 1.0 - 1e-9);
    }
    let ivf: Vec<&Measurement> = ms.iter().filter(|m| m.index == "ivf-lite").collect();
    for w in ivf.windows(2) {
        assert!(w[0].effort < w[1].effort);
        // more cells = a superset of candidates, so no query can lose a true neighbour
        assert!(
            w[0].per_query_recall
                .iter()
                .zip(&w[1].per_query_recall)
                .all(|(a, b)| *b >= *a - 1e-12),
            "IVF recall fell when nprobe rose"
        );
        assert!(w[1].dist_comps > w[0].dist_comps);
    }
    assert_eq!(
        ivf.last().unwrap().dist_recall,
        1.0,
        "probing every cell is exact"
    );
    assert!(
        ivf.last().unwrap().dist_comps > n as f64,
        "and costs MORE than brute force: the centroid scan is overhead"
    );
    Report { name, lid, ms }
}

/// What the binary prints in its summary table, per dataset.
#[derive(Debug, Clone, PartialEq)]
pub struct DatasetResult {
    pub name: &'static str,
    /// The LID estimate (k = 100), averaged over the queries.
    pub lid: f64,
    /// Distance computations per query for IVF-lite and HNSW-lite to reach recall 0.95, if any setting did.
    pub ivf_cost_at_095: Option<f64>,
    pub hnsw_cost_at_095: Option<f64>,
}

/// The three datasets, the summary table, and the two claims about it: HNSW is cheap on the manifold, and the set
/// with the higher LID has the lower IVF recall at the same nprobe.
pub fn compare_datasets(rng: &mut Rng) -> Vec<DatasetResult> {
    let n = 6000;
    let reports = [
        run_dataset(
            "manifold: 8-dim cube in 32 dims",
            manifold(n + 200, 32, 8, rng),
            n,
            rng,
        ),
        run_dataset(
            "clustered: 30 gaussians, 32 dims",
            clusters(n + 200, 32, 30, 1.2, 1.0, rng),
            n,
            rng,
        ),
        run_dataset("uniform: 32 dims", uniform(n + 200, 32, rng), n, rng),
    ];

    println!(
        "\n=== distance computations per query needed to reach a target recall (brute force = {n}) ==="
    );
    println!(
        "  {:<34} {:>6} {:>14} {:>14}",
        "dataset", "LID", "ivf @0.95", "hnsw @0.95"
    );
    for r in &reports {
        let f = |c: Option<f64>| c.map_or("not reached".into(), |c| format!("{c:.0}"));
        println!(
            "  {:<34} {:>6.1} {:>14} {:>14}",
            r.name,
            r.lid,
            f(cost_at(&r.ms, "ivf-lite", 0.95)),
            f(cost_at(&r.ms, "hnsw-lite", 0.95))
        );
    }
    let h =
        cost_at(&reports[0].ms, "hnsw-lite", 0.95).expect("hnsw must reach 0.95 on the manifold");
    assert!(h < 0.25 * n as f64, "hnsw cost {h} on the manifold");
    // difficulty: at the same effort (nprobe = 4) the set with the higher LID has the lower recall
    let at4 = |r: &Report| {
        r.ms.iter()
            .find(|m| m.index == "ivf-lite" && m.effort == 4)
            .unwrap()
            .dist_recall
    };
    let (m, u) = (&reports[0], &reports[2]);
    println!(
        "  IVF nprobe=4: manifold LID {:.1} recall {:.3} vs uniform LID {:.1} recall {:.3}",
        m.lid,
        at4(m),
        u.lid,
        at4(u)
    );
    assert!(m.lid < u.lid && at4(m) > at4(u) + 0.2);
    reports
        .iter()
        .map(|r| DatasetResult {
            name: r.name,
            lid: r.lid,
            ivf_cost_at_095: cost_at(&r.ms, "ivf-lite", 0.95),
            hnsw_cost_at_095: cost_at(&r.ms, "hnsw-lite", 0.95),
        })
        .collect()
}
