# cb-diskann-vamana

Searching a billion 128-dimensional vectors for the nearest neighbours of a query needs the vectors (512 GB as `f32`), and 512 GB of RAM is a rack of
machines. DiskANN's answer is to keep a **graph and the full vectors on an SSD** and only a **compressed copy of every vector in RAM** (32 GB at 32 bytes
each). A query walks the graph, scores the nodes it sees with the compressed copies, reads the few nodes it chooses to expand from the SSD, and ranks
the answer with the exact vectors it read on the way. The design lives or dies on two numbers: how many *sector reads* a query needs and how many
sequential *round trips* to the device those reads are grouped into.

This crate builds every piece in one process and **counts** both numbers, so each design choice shows up as a changed counter:

1. **The Vamana graph** (`vamana.rs`): greedy search, the RobustPrune rule with its alpha parameter, a two-pass build from a random graph, and a medoid
   as the single entry point. A k-nearest-neighbour graph is built as the baseline.
2. **Product quantization** (`pq.rs`): vectors cut into pieces, one k-means codebook per piece, one byte per piece, and per-query distance tables.
3. **The disk index** (`disk.rs`): real 4 KiB sectors holding vector and neighbour list, beam search that batches reads, exact re-ranking, a hot-node
   cache and a graph-aware layout.

The sibling recipes cover other parts of the same area: `cb-mini-vector-database` and `cb-vector-index-updates-persistence` (HNSW and updates),
`cb-spann-disk-ivf-lite` (the other disk design, a partitioned inverted file), `cb-filtered-ann-hybrid-search` (predicates) and `cb-ann-evaluation-harness`
(how to measure recall). This one is the graph-on-SSD design and the arithmetic of its I/O.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-diskann-vamana    # six experiments, ending in "all assertions passed" (about 20 seconds)
cargo test --release -p cb-diskann-vamana   # 23 tests
```

The demo uses 10,000 vectors of 32 dimensions in 20 clusters, R = 32 out-edges per node, a build list of 64 and 200 queries, so that every number below
can be reproduced in seconds. The numbers are from one run on an x86_64 machine; the seeds are fixed, so a rerun prints the same recall and I/O counts.

## Reading order

| Step | File | What to look for |
|---|---|---|
| 1 | `vamana.rs: robust_prune` | The whole pruning rule is one `retain`. Work the collinear example in Part 2 by hand first. |
| 2 | `vamana.rs: Graph::search` | A sorted candidate list of at most `l` entries, expanded nearest-first. The same loop is reused by the build. |
| 3 | `vamana.rs: Graph::build` | Random graph, then two passes. Which candidates go into the prune, and what happens to a neighbour that overflows. |
| 4 | `pq.rs` | `table` once per query, `adc` per node: the only thing RAM is used for at query time. |
| 5 | `disk.rs: DiskIndex::new` | The byte layout of a record, and how nodes are assigned to sectors. |
| 6 | `disk.rs: DiskIndex::search` | One round: take `w` nodes, count the distinct sectors, read them, expand, rescore. |
| 7 | `tests/vamana.rs` | Each test names a property: the prune rule on its definition, the I/O counts on the layout. |

## Part 1: why not a k-nearest-neighbour graph

The simplest graph index links every vector to its R exact nearest neighbours and searches greedily: start somewhere, move to the neighbour closest to the
query, stop when no neighbour is closer. It sounds right and fails on clustered data. Within a cluster every node's nearest neighbours are in the same
cluster, so there is **no edge between clusters**, and a search that starts in the wrong cluster can never leave it.

The demo's first experiment (10,000 vectors, 20 clusters, R = 32) shows it directly:

| Graph | Build | Avg out-degree | Nodes reachable from the entry | Recall@10 at L=10 | at L=30 | at L=100 |
|---|---|---|---|---|---|---|
| Vamana, alpha 1.0 | 1.1 s | 12.3 | 9,998 | 0.873 | 0.987 | 1.000 |
| Vamana, alpha 1.2 | 2.1 s | 30.1 | 9,999 | 0.932 | 0.993 | 1.000 |
| k-nearest-neighbour, R = 32 | 2.0 s | 32.0 | **503** | 0.071 | 0.073 | 0.080 |

The k-NN graph reaches 503 of 10,000 nodes: one cluster. Recall is about the chance of the query's cluster being the entry's cluster, however long the
search list. Making L bigger does not help because the search runs out of graph, not out of list. Vamana's graph is built from a **random** start and
pruned with a rule that keeps long edges, so it is connected and every search finds its cluster.

(The k-NN graph is not a strawman for low-dimensional or unclustered data, where it works well. HNSW and NSG are the practical answers on the same
problem; Vamana is the one that has a single parameter, alpha, to trade degree against path length, which is what makes it suit a disk.)

## Part 2: RobustPrune and the alpha rule

For a node `p` and a pool of candidate neighbours, RobustPrune decides which out-edges `p` keeps:

```text
loop while the pool is not empty:
    p* = the pool member nearest to p            keep p*
    stop if p has R edges
    remove from the pool every v with   alpha * d(p*, v)  <=  d(p, v)
```

The removal test says: *if a node already kept is alpha times closer to `v` than `p` is, then a walk that reaches `p*` is going to get to `v` anyway, so
`p` does not need its own edge to `v`.* With alpha = 1 this is the plain "relative neighbourhood" rule: an edge survives only if no kept neighbour is at
least as close to its target. With alpha greater than 1 the test is **harder to pass**, so fewer candidates are removed, more edges survive, the degree
goes up and the graph has more long edges.

### Worked example (a test in `tests/vamana.rs`)

Four points in the plane: `p` at the origin, `a` at (1, 0), `b` at (2, 0) behind `a`, and `c` at (0, 3) off to the side. The distances are
d(p,a) = 1, d(p,b) = 2, d(p,c) = 3, d(a,b) = 1, d(a,c) = sqrt(10) = 3.16.

1. Pool sorted by distance to `p`: `a`, `b`, `c`. Keep `a`.
2. Test `b`: alpha x d(a,b) = alpha x 1 against d(p,b) = 2. With alpha = 1 or 1.5 the left side is smaller, so `b` is removed: the walk `p -> a -> b` covers it.
   With alpha = 2.5 the left side is 2.5, larger than 2, so `b` is **kept**.
3. Test `c`: alpha x 3.16 is larger than d(p,c) = 3 for every alpha >= 1, so `c` is always kept.

Results: alpha 1.0 gives `[a, c]`, alpha 1.5 gives `[a, c]`, alpha 2.5 gives `[a, b, c]`. The test asserts exactly these three lists.

The code works on **squared** distances (cheaper, no square root), so the test compares `alpha^2 * d2(p*, v)` with `d2(p, v)`. Forgetting the square is the
classic bug here, and the first mutation below is exactly that.

### What alpha buys, measured

The demo's second experiment rebuilds the graph at four alphas (R = 32, 10,000 vectors):

| alpha | Avg degree | Reachable | Recall at L=10 | Greedy walk succeeds | Greedy hops | Smallest L for recall 0.95 |
|---|---|---|---|---|---|---|
| 1.0 | 12.3 | 9,998 | 0.873 | 88 % | 5.7 | 20 |
| 1.1 | 24.1 | 10,000 | 0.958 | 93 % | 4.7 | 10 |
| 1.2 | 30.1 | 9,999 | 0.932 | 76 % | 4.9 | 15 |
| 1.5 | 31.6 | **503** | 0.071 | 4 % | 3.2 | never |

Read it honestly, because it is not the monotone curve the paper's intuition suggests:

* Going from 1.0 to 1.1 or 1.2 more than doubles the degree and improves small-L recall: the graph has more shortcuts. This is the effect alpha is for.
* **Alpha 1.5 broke the graph**: reachability fell to 503. With R capped at 32, a high alpha keeps almost every *close* candidate, the 32 slots fill with
  same-cluster neighbours, and the long edges that connect clusters are crowded out, exactly the k-NN graph's failure. Alpha is only meaningful together
  with the degree cap R and the candidate pool L; the DiskANN paper's alpha of 1.2 is tuned with R = 64 and L = 75 on much larger data.
* The greedy-hop column does **not** fall steadily (5.7, 4.7, 4.9). The paper's claim is a bound on path length with alpha; on this small data set the
  visible benefits are the degree and small-L recall, and this crate does not show a hop-count law. (The greedy walk here is search with L = 1.)
* "Greedy walk succeeds" is the fraction of queries whose single-path walk (no list) lands on the true nearest neighbour. At alpha 1.2 it is 76 %, lower
  than at 1.1, so higher alpha is not simply better even before it breaks.

The takeaway for a real deployment: **alpha, R and L are tuned together, on your data, with a recall target**, and reachability should be monitored.

## Part 3: building the graph

`Graph::build` follows the paper's Algorithm 3:

1. Start from a **random** graph with R out-edges per node (connected with high probability, which is the only thing the first pass needs).
2. Compute the **medoid**, the point nearest the data's centroid. It is the fixed entry for every search, so it must be central.
3. Pass 1 with alpha = 1, then pass 2 with the target alpha. In each pass, visit the nodes in a random order. For each `p`: greedy-search the *current* graph for `p`
   from the medoid with list size L, take every node the search **expanded** plus `p`'s present neighbours as candidates, run RobustPrune to choose `p`'s
   out-edges, then add the **reverse edge** `j -> p` for each chosen `j`. If `j` now has more than R edges, **re-prune** `j`.

Why each piece:

* *Searching the current graph for candidates* finds nodes that are close to `p` and also on the paths that queries will take, which is a better pool than
  the exact nearest neighbours (and much cheaper: no all-pairs distances).
* *Reverse edges* make the graph navigable in both directions: without them nodes that nobody chooses are unreachable. (Mutation 7.)
* *Re-pruning on overflow* keeps the cap with the same rule instead of cutting arbitrary edges. (Mutation 6, not caught at this scale.)
* *The alpha = 1 pass first* builds a sparse, connected skeleton; the alpha pass then adds the long edges to a graph that already navigates.
  (Mutations 8 and 9.)

Build cost in the demo: 1.1 s for alpha = 1.0 and 2.1 s for alpha = 1.2 at 10,000 points; the cost is dominated by the search per node, so it is roughly
`n x L x R` distance computations per pass. At a billion points DiskANN shards the build, which this crate does not.

## Part 4: product quantization and distance tables

A 32-dimensional `f32` vector is 128 bytes. PQ cuts it into `m` pieces (here `m` of 2, 4, 8 or 16 pieces of 16, 8, 4 or 2 dimensions), learns 256 centres per piece by
k-means, and stores a vector as `m` bytes: the number of the nearest centre in each piece. This is lossy: the stored vector is the *concatenation of
centres*, not the original.

Distance from a query `q` to a stored vector is computed **without decoding**:

1. Once per query: for each piece `s` and centre `c`, compute `T[s][c] = d2(q_s, centre[s][c])`. That is `m x 256` small distances.
2. Per candidate node: `sum over s of T[s][code[s]]`, which is `m` lookups and `m` additions, no multiplications.

This is *asymmetric* distance computation (ADC): the query is exact, the stored vector is approximate. A test checks that the sum equals the distance from `q`
to the **decoded** vector, which is what ADC is claimed to be.

The demo's third experiment (L = 50, beam width 4):

| m | Bytes per vector | Mean squared error | Recall using codes only | Recall after exact re-rank |
|---|---|---|---|---|
| 2 | 2 | 24.16 | 0.146 | 0.414 |
| 4 | 4 | 18.93 | 0.202 | 0.535 |
| 8 | 8 | 11.00 | 0.351 | 0.783 |
| 16 | 16 | 1.99 | 0.689 | 0.994 |

Two things to read from it. First, codes alone are poor: even 16 bytes (a 8x compression) gives recall 0.689, because the *ranking* of near neighbours is
exactly where quantization noise is largest. Second, **re-ranking with the exact vectors lifts recall to 0.994 with the same codes**. The graph walk only
needs the codes to be good enough to *steer*; the final order comes from full vectors. That is why the DiskANN design stores a full vector next to each
neighbour list: the vector is read anyway when the node is expanded, so the exact distance is free.

(Real data and real codebooks are friendlier than this synthetic data: the error depends on how much structure the data has. Treat the demo's absolute
recalls as a property of this data set. The ordering of the columns is what transfers.)

## Part 5: the disk index and its I/O

### Layout

A node's record is its vector (4 x dim bytes), the neighbour count (4 bytes) and R neighbour ids (4 x R bytes). With dim 32 and R 32 that is
128 + 4 + 128 = **260 bytes**, so a 4,096-byte sector holds **15 records** (3,900 bytes used, the tail wasted). The whole index is 667 sectors, 2,668 KB. `DiskIndex::new`
writes these bytes into real `Vec<u8>` sectors and `record()` parses them back; a test round-trips every node through both layouts.

RAM holds only the 16-byte PQ codes: 10,000 x 16 = 160,000 bytes (+ the codebooks) in the demo. A test asserts that RAM is `N x m` bytes and nothing else.

### Beam search and the two I/O counters

The search of Part 2 is run with ADC distances, but each step is a **disk operation**, so the loop changes shape. In each *round*:

1. Take the `w` nearest unexpanded entries of the candidate list (the *beam*).
2. Find their sectors, **count each distinct sector once** (two wanted nodes in the same sector cost one read), skip nodes in the hot cache.
3. Read those sectors in one batch (**one round trip**, because an SSD serves queued requests in parallel).
4. For every node read: compute its **exact** distance from the stored vector (for the final ranking), and score its neighbours with the PQ table and insert them
   into the list.

Two counters follow: **sector reads** (work, and wear on the device) and **round trips** (latency, since a round trip costs roughly one device latency
no matter how many sectors it carries, until the queue saturates). A latency model of `round_trips x 100 microseconds` is used in the demo as a stand-in for
a NVMe SSD (UNVERIFIED: real devices vary between about 60 and 200 microseconds and the model ignores CPU time).

### The L x W sweep (m = 16 codes)

| L | W | Recall@10 | Sector reads | Round trips |
|---|---|---|---|---|
| 10 | 1 | 0.657 | 13.9 | 13.9 |
| 10 | 4 | 0.712 | 20.8 | 6.7 |
| 10 | 8 | 0.754 | 31.3 | 5.7 |
| 20 | 1 | 0.897 | 24.5 | 24.5 |
| 20 | 4 | 0.901 | 29.9 | 8.6 |
| 20 | 8 | 0.908 | 39.4 | 6.6 |
| 40 | 1 | 0.985 | 44.2 | 44.2 |
| 40 | 4 | 0.985 | 48.9 | 13.3 |
| 40 | 8 | 0.985 | 57.7 | 8.6 |
| 80 | 1 | 0.999 | 84.1 | 84.1 |
| 80 | 4 | 0.999 | 87.7 | 22.9 |
| 160 | 8 | 1.000 | 173.0 | 22.9 |

(The table omits L = 80 with W = 8 and L = 160 with W = 1 and 4; the demo prints the full grid.)

Reading the table, as an engineer choosing parameters would:

* **L is the recall knob.** Recall rises from 0.657 to 1.000 as L goes from 10 to 160; reads grow roughly linearly in L (about one read per list slot).
* **W is the latency knob.** At L = 40, going from W = 1 to W = 4 cuts round trips from 44.2 to 13.3 (a 3.3x latency cut, 4.4 ms to 1.3 ms in the model) and costs
  4.7 extra reads (11 %). W = 8 cuts the latency again to 8.6 round trips for 13.5 more reads. The returns diminish because the search has fewer *independent* nodes
  to fetch per round than W when the list is short.
* At small L a wider beam also **raises recall** (L = 10: 0.657, 0.712, 0.754): it expands nodes the strict nearest-first order would never reach. At large L it
  does nothing for recall (all 0.985).
* The number to quote is the pair: "recall 0.985 at 48.9 reads in 13.3 round trips, about 1.3 ms in the model". A recall figure without the I/O figure is not a DiskANN result.

### Cache and layout

Two cheaper levers (fifth experiment, L = 50, W = 4):

| Lever | Setting | RAM (KB) | Sector reads | Round trips |
|---|---|---|---|---|
| Layout | identity (node id order) | | 58.5 | 15.9 |
| Layout | BFS from the medoid | | 52.1 | 15.9 |
| Hot cache | depth 0 (medoid only) | 156 | 57.5 | 14.9 |
| Hot cache | depth 1 (33 nodes) | 164 | 53.5 | 13.9 |
| Hot cache | depth 2 (648 nodes) | 318 | 46.9 | 12.7 |
| Hot cache | depth 3 (4,662 nodes) | 1,321 | 22.4 | 8.3 |

* **Layout** puts a node and the nodes it points to in the same sector. A breadth-first order from the medoid places the hot, early nodes together: 11 % fewer reads, no
  extra RAM, identical answers (a test compares them). Round trips do not change because the number of rounds is set by the search path, not the layout.
* **The hot cache** keeps the first levels of the graph around the medoid in RAM (full records, not only codes). Every query passes through them, so
  they are the nodes read most. Depth 3 is 47 % of the whole graph here (4,662 of 10,000) because this graph is small and has a high degree, so the
  cache is not cheap for the last step: 1.3 MB for the 22.4 reads. A real index caches a few levels of a billion-node graph and
  the fraction is tiny.
* The cache **never changes an answer** (a test compares results with and without it for every query): it moves reads from the device to RAM.

### The arithmetic at a billion vectors

The sixth section of the demo prints the sizing for 10^9 vectors, d = 128, R = 64 and a 32-byte PQ code:

| Item | Size |
|---|---|
| Record (128 x 4 + 4 + 64 x 4) | 772 bytes, 5 per 4 KiB sector (3,860 bytes used) |
| SSD for the graph and vectors | about 819 GB |
| RAM for the codes | 32 GB |
| RAM that raw vectors would need | 512 GB |

The 5-records-per-sector number matters: a record that is larger than 4 KiB / 2 would waste almost half of every sector, and a record bigger than a sector
makes every expansion two reads. Index parameters (dim, R) are therefore chosen so that records pack well.

## Asides

* **Why a medoid and not a random entry.** Every search starts at the same node, so the first hops are shared by all queries: those are the nodes the
  hot cache keeps and the layout clusters. A random entry per query would make both useless and lengthen the path.
* **Why the build searches the graph it is building.** The candidate pool for `p` is "nodes met while looking for `p`". If a node is not reachable, it is
  not a candidate for anybody, and this is why the first pass runs from a *random* graph that is already connected.
* **Alpha is not a distance threshold.** It scales one distance in a comparison of two. Large alpha means "an edge is redundant only if it is covered by
  a *much* closer kept node", so redundancy is rarer and edges are kept.
* **The bottleneck is the device, not the CPU.** ADC costs `m` lookups. The exact distance costs `dim` multiply-adds. An SSD read is tens of microseconds. That
  is why all of the design (RAM codes, batching, layout, cache) is about the count of round trips.
* **Why sectors are 4 KiB.** It is the unit the device and the OS page cache work in; reading less costs the same, reading across two costs twice.
* **Recall is measured against exact search.** `exact_knn` is a brute-force scan; recall@10 is the fraction of the true ten that are returned.

## Real systems, mapped

Everything in this table is from memory and **UNVERIFIED** against the sources, since the container reads only this repository.

| This recipe | In real systems |
|---|---|
| `Graph::build` with `robust_prune` and alpha | The Vamana algorithm of the DiskANN paper (Subramanya et al., NeurIPS 2019); the paper's defaults are around alpha 1.2, R 64 and L 75 for large data, from memory. |
| Medoid entry | The DiskANN medoid start; HNSW instead descends through layers of a hierarchy. |
| `Pq`, `table`, `adc` | Product quantization of Jégou et al. (2011); the Faiss `IndexPQ` and `IndexIVFPQ` ADC tables, with SIMD lookups in the fast variants. |
| `DiskIndex` records and sectors | The DiskANN on-disk index file: a header, then fixed-size node records (vector, degree, neighbours) in sector-aligned blocks, with PQ codes loaded into RAM. |
| Beam width `w` | The `beamwidth` search parameter of the DiskANN implementation, to issue several reads at once. |
| Re-ranking with stored vectors | DiskANN returns the nearest by the full-precision vectors read during the walk. |
| Hot-node cache | A cache of the nodes around the medoid; the implementation calls it a node cache and fills it by a breadth-first walk. |
| `Layout::Bfs` | Graph-aware ordering research (reordering for locality), and the sharded builds of billion-point indexes. |
| Not here | FreshDiskANN's streaming inserts and deletes with a merge, filtered search (see `cb-filtered-ann-hybrid-search`), sharded or merged builds for 10^9 points, io_uring or direct I/O, SIMD distance kernels (see `cb-vector-distance-kernels-simd`), OPQ rotation, memory-mapped caching, concurrency. |

## Break it yourself

Each row is a change to the source that the test suite was run against, and the result recorded. "Caught by" is the number of tests that failed.

| # | Mutation | Result |
|---|---|---|
| 1 | alpha used on squared distances without squaring (`a2 = alpha`) | Caught by 1 (the hand-computed collinear example). |
| 2 | no cap at R in the prune | Caught by 11 (degree, I/O count and layout tests). |
| 3 | the prune never discards anything | Caught by 11. |
| 4 | the discard comparison reversed | Caught by 11. |
| 5 | `p` allowed in its own neighbour list | Caught by 2 (the hygiene test). |
| 6 | overflowed neighbour **truncated** instead of re-pruned | **Not caught.** Average degree 8.19 against 8.26 and recall at L=10 0.922 against 0.919 on the test data: the two builds are indistinguishable at 2,000 points. |
| 7 | no reverse edges | Caught by 6 (reachability and every recall test). |
| 8 | second pass also uses alpha 1 | Caught by 1 (the denser-graph test). |
| 9 | single pass with the target alpha | **Not caught.** Recall at L=10 is 0.910 against 0.922 and the degree is higher, a small real difference but inside the noise of 100 queries. |
| 10 | build searches start from node 0, not from the medoid | **Not caught.** Recall at L=10 0.923 against 0.922: with a random start graph on 2,000 points any entry is as good. |
| 11 | the medoid is node 0 | Caught by 1 (the test that checks the medoid against a brute-force computation). |
| 12 | the candidate list is not truncated to L | Caught by 1 (the list-length test added after this mutation was missed). |
| 13 | ADC skips the table lookup of piece 0 | Not run as a mutation: it is a method rename in the harness; the ADC-equals-decoded-distance test is the guard. |
| 14 | rank the answer by the approximate distance, not the exact | Caught by 2 (recall and the re-rank gain). |
| 15 | sectors counted per node instead of de-duplicated | Caught by 2. |
| 16 | a cache hit is still charged as a sector read | Caught by 1. |
| 17 | round trips counted per node rather than per round | Caught by 2. |
| 18 | the beam takes `w + 1` nodes | Caught by 2. |
| 19 | the BFS layout order is broken (nothing is "seen") | Caught by 2 (the record round-trip and the layout comparison). |

The three misses (6, 9, 10) are *quality* mutations: they change recall by about one percentage point at a scale where 100 queries cannot resolve
that. They would show up on the 10,000-point demo with more queries, and on real data. A test that catches them reliably needs thousands of points and
hundreds of queries, which makes the suite slow; this crate records them instead.

## Questions you should now be able to answer

1. A k-NN graph reaches 503 of 10,000 nodes. Why does raising L not help, and what in Vamana's construction prevents the same failure?
2. Work the RobustPrune example by hand for alpha = 1, 1.5 and 2.5. At which alpha does the edge to `b` survive, and why is it the same threshold as `alpha x d(a,b) > d(p,b)`?
3. Why does the code compare `alpha^2` with squared distances?
4. At alpha 1.5 the demo's graph disconnects. What interaction between alpha and R causes it, and how would you detect it in production?
5. Why does exact re-ranking raise recall from 0.689 to 0.994 with the same 16-byte codes, and why is it free in the DiskANN design?
6. A query reads 48.9 sectors in 13.3 round trips at W = 4 and 44.2 in 44.2 at W = 1. Which setting would you ship for a latency target of 2 ms at 100 microseconds per round trip, and what does it cost the device?
7. Why do round trips not fall when the layout changes from identity to BFS, but sector reads do?
8. A record is 2,100 bytes and the sector 4,096. How many records per sector, and what would you change?
9. Why must the cache hold full records and not only codes, and why does it not change answers?
10. What would you measure to decide between this design and a partitioned IVF (`cb-spann-disk-ivf-lite`) for a given SSD and RAM budget?

## What this does not do

* No streaming updates, deletes or merges (FreshDiskANN). The graph is built once.
* No sharded or merged build; the whole data set is built in one pass in RAM.
* No real device. Sectors are `Vec<u8>` in memory and "latency" is `round_trips x 100 microseconds`, a model, not a measurement. Real SSD behaviour (queue depth,
  read amplification, the page cache, io_uring) is not simulated.
* Synthetic clustered Gaussian data, not a real embedding set; absolute recalls and the alpha behaviour should not be carried over to production data.
* Scalar distance code, no SIMD, no OPQ rotation, one thread.
* Fixed seeds, one run per configuration; the demo has no confidence intervals.
