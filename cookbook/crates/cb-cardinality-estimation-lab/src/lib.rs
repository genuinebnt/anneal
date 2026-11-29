//! RECIPE 761 (database): cardinality estimation lab: independence, histogram-join, wander-join sampling, Fast-AGMS sketches and a learned regressor on an IMDB-like schema.
//! LEVEL: advanced
//! Use in: query optimizers, benchmark harnesses for estimators, approximate query processing, learned-optimizer research.   Run: cargo run --release -p cb-cardinality-estimation-lab
//! COMMON USES: PostgreSQL / System R style estimators (independence, uniformity, inclusion: join selectivity 1/max(ndv)), sampling-based
//! estimation (index-based join sampling in HyPer-style research systems, wander join in online aggregation), AGMS / Fast-AGMS sketches for
//! join-size estimation in stream and distributed engines, equi-depth histogram joins in commercial optimizers, MSCN-style learned
//! estimators evaluated with q-error in the Join Order Benchmark literature.
//! Course: CMU 15-799 Query Optimization (Spring 2025), lectures 13-15 (Cardinality Estimation, More Cardinality Estimation, Learned Approaches)

//!
//! WHAT: a LAB. A seeded generator builds six tables of an IMDB-like schema (title, person, cast_info, company, movie_company, movie_keyword)
//! with the properties that break textbook estimators: Zipf-skewed foreign keys (a few blockbuster titles own most cast rows, companies
//! and keywords), a column correlation inside one table (title.kind determines title.genre 85% of the time), a correlation ACROSS a join
//! (person.gender determines cast.role) and a fanout correlation (hot titles are mostly kind 0, so `kind = 0` selects the high-fanout titles).
//! Random 1-4 table conjunctive queries (FK/PK equi-joins plus range/equality filters) are then estimated five ways and compared with the
//! TRUE cardinality obtained by executing the query (bottom-up weight propagation over the join tree, exact):
//! * INDEPENDENCE: prod(filtered base cardinalities) / prod over joins of max(ndv). Perfect single-column marginals are given on purpose,
//!   so every remaining error is caused by the independence / uniformity / inclusion assumptions, not by coarse histograms.
//! * HISTOGRAM JOIN: per join edge, intersect aligned key buckets (64 equi-width buckets with count and ndv, size = sum c1*c2/max(ndv1,ndv2));
//!   fixes skewed fanout across buckets, still assumes predicates independent of join keys.
//! * WANDER JOIN (index-based join sampling): pick a random row of the filtered root, follow indexes to a random matching row of each
//!   neighbour, multiply the observed fanouts. Each walk is an unbiased (Horvitz-Thompson) estimate; more walks, less variance.
//! * FAST-AGMS SKETCH: signed counters per (row, bucket); the dot product of two key sketches is an unbiased estimate of the join size of
//!   the FILTERED inputs, so predicate selectivity and key skew are both captured per edge; multiple edges still combine by independence.
//! * LEARNED: ridge regression (normal equations, hand-written Gaussian elimination) of ln(true cardinality) on a query featurisation: table
//!   and edge indicators, per-column ln-selectivities, the independence and histogram-join estimates, and a few interaction features
//!   (a linear stand-in for the hidden layers of an MSCN). Trained on 1200 queries, evaluated on 500 unseen ones.
//!
//! WHY: Leis et al. showed estimation errors grow exponentially with the number of joins and that they, not the cost model, dominate bad
//! plans. The second half of the lab measures exactly that: for 100 queries over 3-5 tables, every connected left-deep join order is costed
//! with C_out (sum of intermediate result sizes) using TRUE vs ESTIMATED cardinalities, and the REGRET of the order each estimator picks
//! (true cost of its pick / true cost of the optimum) is reported.
//!
//! CHECKS (asserted): the wander-join estimator is unbiased on average (many walks); on queries with correlated predicates the median
//! q-error of the independence estimator exceeds those of the sampling and the learned estimator; independence gets worse with the
//! number of joins; the true-cardinality planner has regret exactly 1 and every estimator regret >= 1.
//! Read: Cost Models: Cardinality Estimation, CMU 15-799 lectures 13-15 https://15799.courses.cs.cmu.edu/spring2025/schedule.html
//!       How Good are Query Optimizers, Really? (Leis et al., VLDB 2015)
//!       Query Optimization Through the Looking Glass, and What We Found Running the Join Order Benchmark (Leis et al., VLDB Journal 2017)
//!       Analyzing the Impact of Cardinality Estimation on Execution Plans in Microsoft SQL Server (Lee et al., VLDB 2023)
//!       Learned Cardinality Estimation: An In-depth Study (Kim et al., SIGMOD 2022)
//!       PostgreSQL planner statistics https://www.postgresql.org/docs/current/planner-stats.html
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was
#![allow(clippy::needless_range_loop)] // the estimators index tables, columns and rows by number, as the formulas do

// Read the modules in the order the lab builds things: schema (the six tables and their skew), query (a query and its
// exact cardinality), stats (the statistics the estimators share), then the five estimators: classic (independence
// and histogram join), wander, sketch and learned. planner costs every join order with an estimator's numbers. The
// checks and the random workload live in `checks/`.
mod classic; // estimators 1 and 2: independence, and the aligned-bucket histogram join
mod learned; // estimator 5: ridge regression on query features
mod planner; // every connected left-deep join order, costed with C_out
mod query; // conjunctive FK/PK join queries and their exact cardinality
mod schema; // the IMDB-like schema, its join edges and the seeded data generator
mod sketch; // estimator 4: Fast-AGMS join sketches
mod stats; // per-column marginals, per-edge ndv and the join indexes
mod wander; // estimator 3: wander join, random walks along the indexes

pub mod checks;

pub use learned::Model;

/// The seeded splitmix64 generator for the data, the workloads and the walks.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix(self.0)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
}

/// The splitmix64 finalizer, also the sketches' hash.
fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
