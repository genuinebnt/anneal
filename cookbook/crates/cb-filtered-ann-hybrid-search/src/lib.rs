//! RECIPE 872 (vectors): filtered ANN (pre / post / in-algorithm filtering with a selectivity planner) and hybrid BM25 + vector search with RRF.
//! LEVEL: advanced
//! Use in: "nearest products under $50 in category X", multi-tenant search, RAG with metadata, and any query that mixes keywords and embeddings.   Run: cargo run --release -p cb-filtered-ann-hybrid-search
//!
//! PART 1, FILTERED ANN. Real queries carry a predicate: `cat = 7 AND price BETWEEN 20 AND 80`. Three ways to combine it with an index:
//!   PRE-filter   resolve the predicate to an id list with attribute indexes (posting lists, sorted array for ranges), then brute-force
//!                the survivors. Exact, cost = #matches. Wins when the filter is very selective (few matches).
//!   POST-filter  run the ANN search for k/selectivity results and drop non-matches. Cheap when most rows match; collapses
//!                when the filter is selective (you must over-fetch ~k/s candidates, and may still return fewer than k).
//!   IN-FILTER    search the graph but keep only MATCHING nodes in the result list, while still EXPANDING through non-matching
//!                nodes (they are the bridges; refusing to cross them disconnects the graph). Works in the middle; at very low
//!                selectivity it wanders the whole graph and a correlated filter (matches all in one cluster) strands the search
//!                far away unless it STARTS near the matches: we keep a per-label medoid as extra entry point, the "start
//!                nodes" idea of Filtered-DiskANN (that paper also adds label-aware edges at build time so the graph restricted to a label stays
//!                connected; Qdrant adds payload-aware extra links, Weaviate/Lucene/Elasticsearch fall back to exact search under a selectivity cutoff).
//! PLANNER: gets the selectivity from the attribute indexes (exact counts; `AttrIndex::estimate` shows the cheap independence estimate for AND and why it is risky near the crossover), looks up
//! a cost table CALIBRATED on training queries (average distance computations and feasibility per log2-selectivity bucket for each
//! plan), and picks the cheapest plan that is feasible (recall >= 0.8 on at least 90% of calibration queries); pre-filter is always feasible.
//! If a graph plan returns fewer than min(k, matches) rows the engine falls back to pre-filter and pays for both (cost is counted).
//!
//! PART 2, HYBRID SEARCH. A small BM25 inverted index (term-at-a-time, tf saturation k1=1.2, length norm b=0.75) and an exact dense
//! retriever run on the same synthetic corpus; each query has a lexical part that misses 40% of the time (the entity word is dropped) and a
//! vector part that is always moderately noisy (relevant docs land at mid ranks), so each retriever alone fails on different queries
//! and RRF profits from AGREEMENT: a relevant doc is in both lists, a distractor usually in one. Fusion by
//! RECIPROCAL RANK FUSION score(d) = sum over lists 1/(c + rank_list(d)), c=60 (ranks only; no score calibration needed) and by
//! WEIGHTED min-max normalised scores (needs calibration; a document missing from a list counts as 0). nDCG@10 and recall@50 are
//! computed against the synthetic relevance set (all docs mentioning the query entity).
//!
//! WHAT IS NOT GUARANTEED: any bound per query. A bucket average cannot tell a lucky query from an unlucky one (in-filter is cheap
//! for a cluster filter when the query lands in one of its clusters, and dear otherwise), so against the plan that turned out cheapest
//! for that one query, even among the plans the planner was allowed to pick, the worst ratio is far above 3x (the run prints both
//! hindsight ratios). The planner deliberately skips a graph plan that is cheap on average but fails recall on
//! more than 10% of the calibration queries in its bucket, because nobody knows in advance which queries will be the failures.
//!
//! VERIFIED: every plan returns only rows satisfying the filter (300 queries x 3 plans); in-filter at ef = 800 matches filtered
//! brute force with recall >= 0.97; on 300 held-out random queries the planner's MEAN effective cost (fallbacks included) is below
//! always-pre-filter and below every other single plan that calibration found reliable in every bucket those queries hit, and the
//! chosen plans keep mean recall >= 0.9; BM25 equals a naive per-document oracle; RRF properties (missing docs, ties by id, symmetry, idempotence, single list
//! keeps order); fusion beats both single retrievers on nDCG@10.
//! COMMON USES: Qdrant filterable HNSW and payload indexes, Weaviate ACORN/filtered search, Elasticsearch/Lucene kNN with filter and the
//! "approximate then exact fallback" cutoff, pgvector (post-filter surprise: HNSW + WHERE returns fewer than k rows), Vespa and
//! OpenSearch hybrid queries (RRF), Pinecone/Milvus metadata filtering.
//! Read: Filtered-DiskANN: Graph Algorithms for Approximate Nearest Neighbor Search with Filters, Gollapudi et al., WWW 2023 (cited by title; the ACM URL returned 403) ;
//! Reciprocal Rank Fusion outperforms Condorcet and individual Rank Learning Methods, Cormack, Clarke, Buettcher, SIGIR 2009 https://plg.uwaterloo.ca/~gvcormac/cormacksigir09-rrf.pdf ;
//! https://arxiv.org/abs/1603.09320 (HNSW) ; Robertson and Zaragoza, "The Probabilistic Relevance Framework: BM25 and Beyond" (cited by title; URL not checked).
//!
//! TRY NEXT:
//!   - [S] Predict, then measure: change `RRF_C` from 60 to 1 and to 1000. Which fusion metric moves, and does the order of `fuse_rrf` outputs change for documents ranked 1 and 2 in only one list?
//!   - [S] In `search_in`, stop expanding non-matching nodes (push only matching nodes into `cand`). At which selectivity bucket does recall collapse, and does the correlated `cluster` filter break first?
//!   - [M] Replace the calibrated cost table in `Planner` by the analytic estimate `alpha * ef / s`; find the query class where its choice is more than 3x worse and explain which assumption failed.
//!   - [M] Real-world port: write `parse_filter("cat = 7 and price < 50")` producing the `Filter` enum, then make `Planner::choose` log (selectivity, plan) per query like an EXPLAIN output.
//!   - [A] PROJECT: put this planner in front of the quantised codes from `scalar_binary_quantization_rescoring` (filter first, rescore after) and swap the in-filter graph for `hnsw_lite`; compare the crossover selectivities.

// Read the modules in this order. Part 1, filtered ANN: collection (vectors, attributes, predicates and the attribute
// indexes), graph (the proximity graph and its filtered search), planner (the three plans and the calibrated planner).
// Part 2, hybrid search: bm25 (the inverted index) and fusion (RRF, weighted fusion and nDCG). The two experiments and
// the synthetic corpus live in `checks/`.
mod bm25; // a BM25 inverted index, term-at-a-time
mod collection; // vectors with attributes, predicates, the attribute indexes
mod fusion; // reciprocal rank fusion, weighted fusion, nDCG@k
mod graph; // a single-layer HNSW-style graph with filtered search and label entry points
mod planner; // pre / post / in-filter plans and the calibrated planner

pub mod checks;

use std::cmp::Ordering;

// The shared mini-harness: the seeded generator, the squared L2 distance, a total order on f32 (for heaps) and
// recall@k.
struct Rng(u64);
impl Rng {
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

fn l2(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
}

#[derive(PartialEq, Clone, Copy)]
struct F(f32);
impl Eq for F {}
impl PartialOrd for F {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for F {
    fn cmp(&self, o: &Self) -> Ordering {
        self.0.total_cmp(&o.0)
    }
}

fn recall(approx: &[usize], exact: &[usize]) -> f64 {
    if exact.is_empty() {
        return 1.0;
    }
    approx.iter().filter(|a| exact.contains(a)).count() as f64 / exact.len() as f64
}
