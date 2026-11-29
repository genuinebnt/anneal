//! RECIPE 720 (database): parallel query execution: morsel-driven pipelines, exchange operators, parallel build/probe, sample sort.
//! LEVEL: advanced
//! Use in: analytical engines, parallel dataframe libraries, shuffle layers of distributed SQL, anything that must use all cores on one query.   Run: cargo run --release -p cb-parallel-query-morsel-exchange
//! COMMON USES: HyPer / Umbra (the morsel-driven design below), DuckDB's pipeline executor, Spark SQL and other shuffle based
//! engines (hash-partition / broadcast / range exchange between stages), the Volcano "exchange operator" of Graefe, partitioned
//! parallel aggregation in PostgreSQL's Parallel Hash and ClickHouse's two-level aggregation.
//! Course: CMU 15-445 Lecture 14 (parallel query execution) and CMU 15-721 (parallel databases: morsels, exchange, parallel joins).
//!
//! WHAT: a miniature parallel executor running two TPC-H flavoured queries over generated tables (all integer arithmetic, so
//! parallel and serial answers are EXACTLY equal, not just close):
//! * Q1-like: scan lineitem, filter on shipdate, GROUP BY (flag, status), SUM/COUNT. A scan-filter-aggregate pipeline.
//! * Q3-like: customer -> orders -> lineitem three-way join, GROUP BY orderkey, SUM(revenue), top-10. Three pipelines separated
//!   by PIPELINE BREAKERS (the hash table builds), the last one probes both tables and feeds an aggregation.
//!
//! INTER- vs INTRA-operator parallelism. Inter-operator: different operators (or pipelines) run at once on different threads,
//! connected by queues; parallelism is capped by the plan's depth and one slow stage throttles the rest. Intra-operator: the SAME
//! operator runs on many threads over different slices of its input; parallelism scales with data. The exchange section below
//! shows the inter-operator style (producer threads feed consumer threads through channels), everything else is intra-operator.
//!
//! MORSEL-DRIVEN PARALLELISM (Leis et al.): the input of a pipeline is cut into small fixed-size MORSELS (here 1024 rows, in the
//! paper ~100k). Worker threads pull the next morsel from a shared dispatcher (one atomic `fetch_add`), run the WHOLE pipeline
//! on it (filter, probe, partial aggregate) and keep their results in THREAD-LOCAL state, so the hot loop touches no locks.
//! Because morsels are claimed dynamically, a fast or lucky thread simply takes more of them: load balancing is automatic and
//! skew (a few morsels that cost 100x more) cannot idle the other cores. `StealQueues` is the NUMA-flavoured variant: every
//! worker first drains its OWN contiguous lane (locality) and only then steals single morsels from the others.
//! Static partitioning (one slice per thread, decided up front) is the contrast: it is only as fast as its unluckiest slice.
//!
//! PIPELINE BREAKERS: a hash-join build must finish before probing starts, an aggregation must see all input before emitting. A
//! pipeline is the maximal chain of operators between breakers; the scheduler runs pipelines one after another, each one
//! morsel-parallel. Three ways to build the shared table (`Mode`):
//! * Serial: workers scan in parallel but ONE thread inserts everything. Simple, and the textbook Amdahl bottleneck.
//! * Striped: all workers insert concurrently into one logical table made of 64 lock-protected stripes (lock striping stands
//!   in for the lock-free CAS table of the paper; no unsafe needed). Contention is low because stripes are many.
//! * Partitioned: workers first hash-partition rows into thread-local buffers, then phase two builds each partition's table
//!   in parallel with NO sharing at all. Costs one extra pass, scales best. The same trick parallelises the final aggregate
//!   merge (a thread-local table per worker merged serially vs. partition-wise merge in parallel).
//!
//! EXCHANGE operators move rows between pipelines running on different threads: HASH-PARTITION (equal keys meet at one
//! consumer, so a GROUP BY needs no merge), BROADCAST (a small table is copied to every consumer so the big side never moves),
//! GATHER / MERGE (many sorted streams become one; a k-way merge keeps the order). PARALLEL SORT is a sample sort: sample,
//! pick splitters, range-partition exchange, sort each range independently, concatenate: no serial merge at all, compared here
//! against local sort + gather-merge whose final merge is serial.
//!
//! AMDAHL: speed-up <= 1 / (s + (1 - s)/n) where s is the serial fraction. The scaling table prints the serial seconds that were
//! measured inside the 1-worker run, the Amdahl prediction from them, and the observed speed-up. Serial build and serial merge
//! are exactly the `s`. (Timings are printed, never asserted: they depend on the machine and its core count.)
//!
//! CHECKS: 200 random queries (Q1 with random cutoffs, Q3 with random segment / date / build mode) on skewed tables; each answer
//! for 1, 2, 4 and 8 workers must equal a row-at-a-time oracle written independently of the parallel code. Exchanges, sorts and
//! the stealing dispatcher are checked the same way (every morsel processed exactly once).
//! Read: Morsel-Driven Parallelism https://db.in.tum.de/~leis/papers/morsels.pdf   CMU 15-445 https://15445.courses.cs.cmu.edu/fall2024/
//!       CMU 15-721 https://15721.courses.cs.cmu.edu/spring2024/

// Read the modules in this order: tables (the data), morsels (the scheduler), hash_build (the pipeline breaker, three
// ways), queries (Q1 and Q3 and their oracles), exchange (moving rows between threads, and parallel sorts) and skew
// (why dynamic morsels beat static slices). Each one uses only the modules before it.
mod exchange; // hash-partition, broadcast and gather-merge exchanges, sample sort
mod hash_build; // serial, striped and partitioned hash-table builds
mod morsels; // the atomic morsel dispatcher, stealing lanes, run_pipeline
mod queries; // Q1 and Q3, parallel and oracle
mod skew; // static slices vs dynamic morsels vs stealing
mod tables; // the columnar tables and their generator

pub mod checks;
