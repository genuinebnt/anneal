//! RECIPE 875 (vectors): evaluating ANN indexes honestly: recall definitions, Pareto curves, tail latency, dataset difficulty (contrast, LID, hubness), out-of-distribution queries.
//! LEVEL: intermediate
//! Use in: choosing or tuning a vector index, reading vendor benchmarks, regression-testing recall in CI.   Run: cargo run --release -p cb-ann-evaluation-harness
//!
//! THE QUESTION a benchmark must answer is not "how fast is index X" but "at the recall I need, on data like mine, what does a query cost,
//! what does the index cost to build and to hold, and how bad is the slowest 1%". A speed number without a recall number means nothing,
//! because every ANN index can be made arbitrarily fast by returning worse answers.
//!
//! THREE RECALL DEFINITIONS (all in this file, all checked on hand-computed cases):
//!   * ID RECALL: |returned ids intersect true ids| / k. Simple, but WRONG under ties: with duplicate or equidistant vectors there are many
//!     correct answer sets and an index is punished for picking a different one.
//!   * DISTANCE-THRESHOLD RECALL (what ann-benchmarks uses): count returned items whose distance is <= the true k-th distance (+ epsilon).
//!     Tie-safe. Requires the returned DISTANCES to be recomputed or trusted: an index that reports approximate distances (PQ, SQ) must be
//!     scored with exact distances of the ids it returned, which is what `evaluate` does.
//!   * APPROXIMATION RATIO: mean over ranks i of dist(returned_i) / dist(true_i) with TRUE (not squared) distances. 1.0 is perfect. It says
//!     how much worse the misses are: recall 0.5 with ratio 1.01 may be fine for a recommender, recall 0.5 with ratio 3 is not. It hides
//!     short results, so the count of missing results is reported next to it.
//!
//! METHODOLOGY (the ann-benchmarks method, reproduced in miniature): sweep each index's QUERY-TIME knob (nprobe, ef) on a fixed build,
//! plot (recall, queries per second) and keep only the PARETO FRONTIER: points for which no other point has both higher-or-equal recall and
//! lower-or-equal cost, with one strictly better. Compare indexes by their frontiers, never by one hand-picked setting each. Report build
//! time and memory beside the curve. Here the frontier is computed on DISTANCE COMPUTATIONS PER QUERY, which is deterministic and
//! machine-independent; QPS and p50/p95/p99 latency are PRINTED ONLY. Distance counts are a proxy, not speed: they ignore cache misses
//! (graph traversal jumps through memory, a scan streams), so two indexes with equal counts can differ severalfold in wall-clock time.
//! TAIL LATENCY: report percentiles, not means. A query fanned out to 100 shards waits for the slowest, so with independent shards the chance
//! that at least one is above its own p99 is 1 - 0.99^100 = 63%.
//!
//! DATASET DIFFICULTY. Results do not transfer between datasets, and these numbers say why:
//!   * DISTANCE CONCENTRATION: in high dimension, for i.i.d. coordinates, (d_max - d_min)/d_min shrinks: the "nearest" neighbour is hardly
//!     nearer than a random point (Beyer et al., "When Is Nearest Neighbor Meaningful?").
//!   * RELATIVE CONTRAST (He, Kumar, Chang, "On the Difficulty of Nearest Neighbor Search"): mean distance / nearest distance. Near 1 = hard.
//!   * LOCAL INTRINSIC DIMENSIONALITY: how fast the number of points grows with the radius around a query. Maximum-likelihood estimate from
//!     the k nearest distances r_1 <= ... <= r_k:  LID = -1 / mean_i ln(r_i / r_k). It measures the manifold, not the ambient dimension: 8-dim
//!     data embedded in 64 dims scores like 8-dim data. The estimator is noisy and tends to read LOW when the true dimension is high.
//!   * HUBNESS (Radovanovic et al., "Hubs in Space"): N_k(x) = how many points list x among their k nearest. In high intrinsic dimension
//!     the distribution of N_k gets a long right tail: a few "hubs" appear in very many neighbour lists and some points in none.
//!   * OUT-OF-DISTRIBUTION QUERIES (text queries against image embeddings is the classic case): the index was built (k-means centroids, graph
//!     edges) for the data distribution, so recall measured on in-distribution queries need not transfer. It is NOT automatically lower: a mild
//!     shift can leave recall unchanged or raise it (the run prints one). Tune on queries drawn like PRODUCTION queries and measure.
//!
//! VERIFIED: recall, ratio and percentile functions on hand-computed cases; metamorphic properties on random inputs (replacing a wrong
//! result by a missing true one never lowers recall, result order does not matter, an exact answer scores 1); ties: with duplicated
//! vectors id recall is below 1 while distance recall is exactly 1; the Pareto function against an O(n^2) oracle and its invariants;
//! brute force has recall exactly 1.0; IVF-lite recall is non-decreasing in nprobe per query and 1.0 at nprobe = nlist; the HNSW-lite
//! reaches recall >= 0.95 on the low-intrinsic-dimension set at fewer than 25% of the brute-force distance computations; relative contrast
//! falls and hubness skew rises with dimension on uniform data; LID recovers the dimension of a 2-dim and 8-dim manifold embedded in 64
//! dims; the uniform set has higher LID than the manifold set and more than 0.2 lower IVF recall at nprobe = 4; queries drawn around UNSEEN
//! cluster centres lose more than 0.1 IVF recall at nprobe 1 and 2.
//! LIMITS: n is a few thousand, so every number is about the METHOD, not about which index wins at scale. The last two claims are
//! observations on these seeded datasets, not theorems.
//!
//! COMMON USES: ann-benchmarks and VectorDBBench reports, recall regression tests in Lucene/Qdrant/Weaviate CI, choosing `ef_search` /
//! `nprobe` for a service-level objective, shadow evaluation of a new index against exact search on sampled production queries.
//! Read: ann-benchmarks https://ann-benchmarks.com and its paper, Aumueller, Bernhardsson, Faithfull https://arxiv.org/abs/1807.05614 ;
//! HNSW, Malkov and Yashunin https://arxiv.org/abs/1603.09320 ; cited by title only: Beyer et al., "When Is Nearest Neighbor Meaningful?" (ICDT 1999);
//! He, Kumar and Chang, "On the Difficulty of Nearest Neighbor Search" (ICML 2012); Radovanovic, Nanopoulos and Ivanovic, "Hubs in Space"
//! (JMLR 2010); Amsaleg et al., "Estimating Local Intrinsic Dimensionality" (KDD 2015); Dean and Barroso, "The Tail at Scale" (CACM 2013).
//!
//! TRY NEXT:
//!   - [S] Predict, then measure: change k from 10 to 1 and to 100. Which index's frontier moves most?
//!   - [S] Add a "recall 0.99" column to the "cost to reach a target recall" table. How much more does the last 4% cost than the first 95%?
//!   - [M] Add a third index to the harness by implementing `AnnIndex` for a random-hyperplane LSH, without changing `sweep` or `pareto`.
//!   - [M] Replace `ratio` with the tie-aware nDCG of the returned list and find a pair of result lists that the two metrics rank differently.
//!   - [A] PROJECT: point this harness at the indexes in `scalar_binary_quantization_rescoring` and `spann_disk_ivf_lite`; add a second cost
//!     axis (bytes read per query) and compute a three-way Pareto frontier.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in the order a benchmark is built: data (the generators and the exact answers), metrics (the
// measuring instruments), index and hnsw (three indexes behind one trait), harness (run, score, sweep, print), and
// difficulty (why results do not transfer between datasets). The checks and the experiments are in checks/.
pub mod checks;
mod data; // Mat, three generators, l2, exact top-k
mod difficulty; // relative contrast, LID, hubness
mod harness; // evaluate, sweep, the table, cost at a target recall
mod hnsw; // HNSW-lite
mod index; // the AnnIndex trait, brute force, IVF-lite
mod metrics; // id recall, distance recall, ratio, percentiles, Pareto

/// The seeded xorshift64 generator every dataset, index build and random check draws from. The seed must not be zero.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
    fn gauss(&mut self) -> f32 {
        let (u, v) = (self.unit(), self.unit());
        ((-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()) as f32
    }
}
