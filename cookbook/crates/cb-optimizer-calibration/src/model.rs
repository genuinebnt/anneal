//! The planner's side: statistics, cardinality estimates, predicted counters, and the cost model.
use crate::engine::{Access, Counters, DOMAIN, Db, FEATURES, Join, Plan, Query};

/// Equi-width histograms of the two filter columns plus the table sizes.
#[derive(Clone, Debug)]
pub struct Stats {
    pub nr: usize,
    pub ns: usize,
    pub nk: u32,
    buckets: usize,
    hist_x: Vec<usize>,
    hist_y: Vec<usize>,
}

impl Stats {
    /// Like `ANALYZE`: one pass over the data.
    pub fn analyze(db: &Db, buckets: usize) -> Stats {
        let mut hx = vec![0; buckets];
        let mut hy = vec![0; buckets];
        for row in &db.r {
            hx[(row.x as usize * buckets / DOMAIN as usize).min(buckets - 1)] += 1;
            hy[(row.y as usize * buckets / DOMAIN as usize).min(buckets - 1)] += 1;
        }
        Stats { nr: db.r.len(), ns: db.s.len(), nk: db.nk, buckets, hist_x: hx, hist_y: hy }
    }

    fn sel(&self, h: &[usize], lo: u32, hi: u32) -> f64 {
        // the fraction of rows in [lo, hi), interpolating inside the buckets at the ends
        let w = DOMAIN as f64 / self.buckets as f64;
        let mut rows = 0.0;
        for (b, &n) in h.iter().enumerate() {
            let (b_lo, b_hi) = (b as f64 * w, (b + 1) as f64 * w);
            let overlap = (hi as f64).min(b_hi) - (lo as f64).max(b_lo);
            if overlap > 0.0 {
                rows += n as f64 * overlap / w;
            }
        }
        rows / self.nr as f64
    }

    pub fn sel_x(&self, q: &Query) -> f64 {
        self.sel(&self.hist_x, q.x_lo, q.x_hi)
    }
    pub fn sel_y(&self, q: &Query) -> f64 {
        self.sel(&self.hist_y, q.y_lo, q.y_hi)
    }
    /// The fraction of R's join keys that find a match in S.
    pub fn match_fraction(&self) -> f64 {
        (self.ns as f64 / self.nk as f64).min(1.0)
    }
}

/// Estimated cardinalities for one query.
#[derive(Clone, Copy, Debug)]
pub struct Est {
    /// rows with x in range
    pub x_rows: f64,
    /// rows passing both predicates
    pub rows: f64,
    /// join output rows
    pub matches: f64,
}

/// How the planner combines the two predicates' selectivities.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cards {
    /// `sel_x * sel_y`: the independence assumption
    Independence,
    /// `sel_x * sel_y^alpha` with `alpha` learned from executed queries (`fit::fit_alpha`)
    Alpha(f64),
}

pub fn estimate(st: &Stats, q: &Query, cards: Cards) -> Est {
    let (sx, sy) = (st.sel_x(q), st.sel_y(q));
    let sel = match cards {
        Cards::Independence => sx * sy,
        Cards::Alpha(a) => sx * sy.powf(a),
    };
    let rows = st.nr as f64 * sel;
    Est { x_rows: st.nr as f64 * sx, rows, matches: rows * st.match_fraction() }
}

/// What the planner knows exactly when told the true cardinalities: the oracle for isolating constant errors from cardinality errors.
pub fn exact_est(t: &crate::engine::Truth) -> Est {
    Est { x_rows: t.x_rows as f64, rows: t.rows as f64, matches: t.matches as f64 }
}

fn nlogn(n: f64) -> f64 {
    if n <= 1.0 { 0.0 } else { n * n.log2() }
}

/// The counters a plan *would* produce, computed from estimated cardinalities. When `est` is exact these equal the measured counters, except for
/// the sort (`n log2 n` approximates the comparator calls) and the merge (`n + ns` bounds the steps).
pub fn predict(st: &Stats, plan: &Plan, e: &Est) -> Counters {
    let (nr, ns) = (st.nr as f64, st.ns as f64);
    let mut c = [0f64; FEATURES]; // seq, idx_entries, heap, pred, build, probe, compares, idx_probes, output
    match plan.access {
        Access::SeqScan => {
            c[0] += nr;
            c[3] += nr + e.x_rows;
        }
        Access::IndexScan => {
            c[1] += e.x_rows;
            c[2] += e.x_rows;
            c[3] += e.x_rows;
        }
    }
    let n = e.rows;
    match plan.join {
        Join::HashBuildR => {
            c[4] += n;
            c[0] += ns;
            c[5] += ns;
        }
        Join::HashBuildS => {
            c[0] += ns;
            c[4] += ns;
            c[5] += n;
        }
        Join::IndexNL => {
            c[7] += n;
            c[2] += e.matches;
        }
        Join::SortMerge => {
            c[0] += ns;
            c[6] += nlogn(n) + nlogn(ns) + n + ns;
        }
        Join::NestedLoop => {
            c[0] += ns;
            c[6] += n * ns;
        }
    }
    c[8] += e.matches;
    let r = |x: f64| x.round().max(0.0) as u64;
    Counters { seq_tuples: r(c[0]), index_entries: r(c[1]), heap_fetches: r(c[2]), pred_evals: r(c[3]), hash_build: r(c[4]), hash_probe: r(c[5]), compares: r(c[6]), index_probes: r(c[7]), output: r(c[8]) }
}

/// A cost model: one weight per counter.
#[derive(Clone, Debug, PartialEq)]
pub struct Weights(pub [f64; FEATURES]);

impl Weights {
    pub fn cost(&self, c: &Counters) -> f64 {
        c.to_vec().iter().zip(self.0.iter()).map(|(f, w)| f * w).sum()
    }
}

/// Weights for a machine whose real costs are known (the tests' "hardware"), in nanoseconds per counter unit.
pub fn hardware_weights() -> Weights {
    //            seq  idx_ent heap  pred  build probe cmp   idx_probe out
    Weights([2.0, 3.0, 14.0, 1.0, 20.0, 10.0, 2.5, 25.0, 5.0])
}

/// Weights as a textbook would set them: random access very expensive, hashing cheap. Right for some machine, wrong for this one.
pub fn default_weights() -> Weights {
    Weights([1.0, 2.0, 40.0, 0.25, 2.0, 1.0, 0.5, 4.0, 1.0])
}

/// The plan with the lowest predicted cost.
pub fn choose(st: &Stats, w: &Weights, e: &Est) -> Plan {
    let mut best: Option<(f64, Plan)> = None;
    for p in crate::engine::all_plans() {
        let cost = w.cost(&predict(st, &p, e));
        if best.is_none_or(|(b, _)| cost < b) {
            best = Some((cost, p));
        }
    }
    best.unwrap().1
}
