# cb-property-graph-traversal

A graph database answers "who are the friends of Ada's friends who like jazz?" by walking from one vertex to its neighbours and on to
theirs, not by joining tables. This crate builds the layer under that: how adjacency is stored so a hop is a slice, how a search
decides what to read, what a variable-length pattern like `(a)-[*1..5]->(b)` actually means, and why the triangle query is the first
query where a tree of binary joins is provably the wrong plan.

It does not parse Cypher. It is the physical layer a Cypher or SQL/PGQ planner would call. Four short chapters, each with an
experiment you can run.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-property-graph-traversal    # six experiments on a 200,000-vertex graph, ending in "all assertions passed"
cargo test --release -p cb-property-graph-traversal   # 18 tests: every algorithm against a plain reference on random graphs
```

## Reading order

| File | What it holds |
|---|---|
| `src/graph.rs` | `Csr` (compressed sparse row), `typed_range`, `Graph` with forward and reverse adjacency. |
| `src/bfs.rs` | `bfs_top_down`, `bfs_hybrid` (direction-optimising), `shortest_path_bidir`, `dijkstra`. |
| `src/paths.rs` | `count_paths` under walk, trail and simple-path semantics, `reachable_by_walk`, `chain_flat` and `chain_factorized`. |
| `src/triangles.rs` | `Adj`, the binary-join plan, the intersection plan (merge, gallop, adaptive), reordering by degree. |
| `src/generate.rs` | Random, preferential-attachment and hub graphs. |
| `tests/graph.rs` | The reference implementations and the 18 tests. |

## Part 1: storage, and why a hop is cheap

A vertex's neighbours must be reachable without a search. **Compressed sparse row (CSR)** keeps three parallel arrays for all edges and
one offset array per vertex:

```text
off  = [0, 3, 3, 4, 4]          vertex v's edges are positions off[v] .. off[v+1]
dst  = [2, 1, 3, 0]             where each edge goes
ty   = [0, 1, 1, 0]             its relationship type (KNOWS = 0, LIKES = 1, ...)
```

That is the test `csr_layout_and_typed_ranges`: vertex 0 has edges to 2 (type 0) and to 1 and 3 (type 1); vertex 1 has none; vertex 2
has one back to 0. Following an edge is an array index, with no pointer to chase and no hash lookup. The whole adjacency of a vertex is
contiguous, so reading it is a sequential scan the CPU prefetches. The reverse graph is a second CSR built from the reversed edges, so
"who points at me" is as cheap as "whom do I point at".

Edges of a vertex are sorted by (type, destination). That one choice gives **typed adjacency**: the edges of one relationship type
form a contiguous slice found with two binary searches inside the vertex's own range.

```rust
pub fn typed_range(&self, v: V, ty: u8) -> Range<usize> {
    let r = self.range(v);
    let s = &self.ty[r.clone()];
    let lo = s.partition_point(|&t| t < ty);
    let hi = s.partition_point(|&t| t <= ty);
    r.start + lo..r.start + hi
}
```

**Experiment 1.** The biggest hub in the 200,000-vertex test graph has 2,368 edges, 751 of them KNOWS. KNOWS-of-KNOWS from it is 9,338
paths. Reading only typed slices touches 9,338 adjacency entries; scanning every neighbour's full list and discarding the other types
touches 26,870. Over a whole-graph BFS the same trick reads 664,810 entries instead of 1,999,970. The graph has three types, so a
query on one of them reads about a third.

> **Aside: why not a hash map per vertex, or a linked list of edge records.** A linked list (the original Neo4j record layout:
> each relationship record points to the next one of its start and end vertex) makes inserting an edge O(1) and makes a traversal
> one cache miss per edge. CSR makes a traversal one cache miss per *vertex* and inserting an edge a rebuild. Systems that need both
> (Neo4j's newer stores, Kuzu, Dgraph) keep a CSR-like layout per chunk and absorb writes in a small mutable structure that is merged
> in. This crate is the read-optimised half and is immutable once built.

> **Aside: multigraph.** Two edges may join the same pair of vertices with the same type, and an edge may be a self-loop. Both are
> kept and tested, because they change the answers of Part 3: a trail may use each of two parallel edges once.

## Part 2: breadth-first search, and when to stop searching from the front

**Top-down BFS** takes the frontier (the vertices at distance *d*), reads every one's neighbours, and the unvisited ones become the
frontier at *d* + 1. Each adjacency entry is read once, so the cost is the sum of the degrees: 1,999,970 reads for the test graph.

The waste shows in the middle levels of a social graph. After two hops the frontier holds most of the graph, and nearly every
neighbour it reads is already visited. Those reads are pure overhead.

**Direction-optimising BFS** (Beamer, Asanovic and Patterson) turns the question around when the frontier is large: instead of
"for each frontier vertex, find its unvisited neighbours", ask "for each unvisited vertex, is any in-neighbour in the frontier?" and stop at
the first yes. An unvisited vertex in a dense graph usually finds one after reading one or two in-neighbours.

```rust
for v in 0..n {                                   // bottom-up level
    if dist[v] != NONE { continue; }
    for &u in inn.neighbors(v as V) {
        st.edges_examined += 1;
        if in_frontier[u as usize] { dist[v] = level; next.push(v as V); break; }
    }
}
```

The switch uses two numbers. Go bottom-up when `frontier edges × alpha > unvisited edges` (alpha 14 in the paper), and back when
`frontier size × beta < n` (beta 24).

**Experiment 2.** On the same graph from the biggest hub, with identical distances:

| | adjacency entries read | vertices looked at | levels |
|---|---|---|---|
| top-down | 1,999,970 | - | 4 |
| hybrid | 424,906 | 400,000 | 4, of which 2 bottom-up |

The hybrid reads 4.7 times fewer adjacency entries. It pays 200,000 vertex checks on each bottom-up level, because it must see which
vertices are still unvisited; that is why the table keeps the second column. On this machine the hybrid ran in about a third of the
time of top-down (6 ms against 11 to 20 ms over runs; the timings move a lot between runs, the entry counts do not).

The result depends on the graph. Beamer's argument is for graphs with a small diameter and a heavy-tailed degree distribution, like
social networks. On a road network, with a diameter in the hundreds and a frontier that stays small, bottom-up never pays and the
switch condition keeps the search top-down. The test `hybrid_bfs_gives_the_same_distances_for_every_threshold` runs five settings
from "never bottom-up" to "always bottom-up" and requires the same distances from all, because the switch is only allowed to change
the cost.

> **Aside: what bottom-up needs.** It needs the reverse CSR, which a graph database often keeps anyway to answer incoming-edge
> patterns. On a directed graph the bottom-up step looks at in-neighbours, so a one-directional store cannot use it.

**Shortest path.** To find one path between two named vertices, searching from both ends is far cheaper than from one: two searches
of depth *d*/2 touch about 2·b^(d/2) vertices where one of depth *d* touches b^d. The implementation expands, at each step, the side
whose frontier has fewer outgoing edges, finishes the whole level, and keeps the *shortest* meeting found in it.

**Experiment 3.** Thirty random pairs on the test graph, mean 4.2 hops: bidirectional search reads 1,789 adjacency entries per query. A full
one-sided BFS reads 1,999,970. The comparison flatters bidirectional search, since a one-sided search can stop when it reaches the
target and would read less than the whole graph. On a graph this small-world, though, the level before the target holds most of
the graph, so the true gap is of the same order. I did not measure the early-stopping variant.

**Dijkstra** replaces the queue with a priority queue when edges carry weights, and skips stale heap entries (a vertex pushed
earlier at a larger distance). It is tested against Bellman-Ford on 60 random graphs with parallel edges and unreachable vertices,
and every parent link is checked to add up to the stored distance.

## Part 3: what `(a)-[*min..max]->(b)` means

A variable-length pattern is ambiguous until you say whether the path may repeat things. Three answers are in use:

| Semantics | Rule | Cost | Used by |
|---|---|---|---|
| **Walk** | anything may repeat | `max × edges`, by counting per level | SQL recursive CTEs without a cycle guard; GQL's `WALK` |
| **Trail** | no edge twice | enumeration, exponential | Cypher's default for `[*]` |
| **Simple path** | no vertex twice | enumeration, exponential | `SIMPLE`/`ACYCLIC` in GQL and SQL/PGQ |

**Worked example.** Edges 0→1, 1→2, 2→0, 0→2, 2→3. Paths that start at 0 and have length exactly *L*:

| L | walks | trails | simple |
|---|---|---|---|
| 1 | 2 | 2 | 2 |
| 2 | 3 | 3 | 2 |
| 3 | 4 | 3 | 1 |
| 4 | 5 | 2 | 0 |
| 5 | 7 | 2 | 0 |
| 6 | 9 | 0 | 0 |

Length 2, simple: 0→1→2 and 0→2→3. The walk 0→2→0 is also allowed as a walk and a trail, because it uses two different edges, but it
returns to vertex 0, so it is not a simple path. Length 3, trail: 0→1→2→0, 0→1→2→3 and 0→2→0→1 are trails; 0→2→0→2 is not, because it
uses the edge 0→2 twice (it is a walk). By length 6 there are 9 walks, since the cycle can be gone around, and no trail, because the
graph has only five edges.

The walk count grows only polynomially in the edge count; the trail and simple-path counts need to visit every path. On a complete
graph of 8 vertices, lengths 1 to 7, the demo counts 960,799 walks in a couple of microseconds, 13,699 simple paths in about 200
microseconds, and 742,742 trails in about 6 milliseconds. At 30 vertices the enumerations are out of reach and the walk count
is still instant.

**Use the cheap meaning when it is enough.** `reachable_by_walk` returns the set of distinct endpoints reachable by a walk of length
`min..=max` in `max × edges` time, however many paths there are. Many "friends within 3 hops" queries only need the set. A planner that
sees `DISTINCT b` after a variable-length expansion can switch to it. This crate does not have that planner; it shows the operator.

**Factorised chain patterns.** `(a)-->(b)-->(c)-->...` normally produces one row per partial match and each hop multiplies the row
count. Kuzu's observation: store, for each vertex reached, *how many* ways it was reached, and propagate the multiplicity.
The experiment is a layered graph, 6 layers of 10 vertices, every vertex joined to every vertex in the next layer. A five-hop
chain from the first layer has 10⁶ matches. `chain_flat` holds 1,000,000 rows at its peak; `chain_factorized` holds 10 entries. The counts
match, tested on 30 random graphs with typed and reverse hops. The catch: factorisation only works when the next operator needs the
multiplicity, not the individual path. A query that returns the paths must still produce them.

## Part 4: triangles, and why joins are the wrong tool

The query "find three people who all know each other" is a join: R(a,b) ⋈ S(b,c) ⋈ T(a,c). A relational optimiser joins two of
the three first. Any pair gives all paths of length two (a-b-c, "wedges") before the third edge is checked.

**The hub instance.** One hub joined to *k* leaves, the leaves paired up. The wedges through the hub number *k*(*k*−1)/2; the
triangles number *k*/2, each from one pair. For *k* = 2000:

| Plan | triangles | wedges built | comparisons |
|---|---|---|---|
| binary join (natural ids, hub in the middle) | 1,000 | 1,001,000 | 1,006,000 |
| binary join, vertices ordered by degree | 1,000 | 1,000 | 1,000 |
| intersection plan | 1,000 | 0 | 11,233 |

The binary plan builds a million intermediate rows to find a thousand triangles, and the gap is quadratic in *k*. Ngo, Porat, Ré and Rudra
proved that no plan made of binary joins can avoid this on all inputs: the output of a triangle query can never exceed
about E^1.5 rows (the **AGM bound**), but a binary plan's intermediate result can reach E². A **worst-case optimal join** meets the
bound by choosing one *variable* at a time instead of one *relation* at a time:

```rust
for a in 0..n {
    let ha = adj.higher(a);                          // neighbours of a above a
    for &b in ha {                                   // every edge a < b
        st.triangles += intersect_count(ha, adj.higher(b), mode, &mut st.comparisons);   // every c above both
    }
}
```

`c` is never enumerated against a list of wedges. It is found as the intersection of two sorted lists, and each triangle is counted
once because `a < b < c`. Nothing is stored.

**Intersecting sorted lists** has three variants. *Merge* walks both lists together, costing |A|+|B|. *Gallop* walks the shorter list and
for each element doubles a step through the longer one, then binary searches inside the last step, costing about |A| log |B|. A list
of 3 elements against a list of 100,000 costs the gallop less than a hundredth of the comparisons of a merge (a test asserts it).
*Adaptive* gallops when one list is more than 16 times longer. It is tested against a `contains` loop on 500 random pairs including
empty lists.

**The honest second experiment.** The same three plans on the 200,000-vertex social graph (4,831 triangles):

| Plan | wedges built | comparisons | time (varies by run) |
|---|---|---|---|
| binary join | 4,942,164 | 31,820,047 | 56 to 100 ms |
| binary join, by degree | 4,496,157 | 15,439,224 | 55 to 135 ms |
| intersection, merge | 0 | 49,740,451 | 180 to 240 ms |
| intersection, by degree, adaptive | 0 | 7,202,730 | 110 to 165 ms |

Here the worst-case-optimal plan is **not faster**. The graph was grown by preferential attachment, so early, high-degree vertices
have low ids and the natural order already puts hubs first, which is the order that keeps wedges away from hubs. There is no hub in
the middle. Ordering by degree together with galloping cuts the intersection plan's comparisons about seven-fold (49.7 to 7.2 million) and halves the binary plan's, but the binary
plan's wedge counts stay in the millions, and its probe of the closing edge is one binary search. What a worst-case-optimal join
buys is a guarantee: no input, however adversarial, can blow it up, and on the hub instance it is 90 times cheaper. It does not buy
a faster plan on every graph. Real systems that use it (Kuzu, LogicBlox, Umbra) pick it when the optimiser sees a cyclic pattern with
skewed degrees, and use ordinary joins elsewhere.

> **Aside: vertex order is a plan choice.** Putting the hub last makes `higher(hub)` empty, so the hub is never expanded. That one
> renumbering took the binary plan from 1,001,000 wedges to 1,000 on the hub instance. A worst-case-optimal plan with a bad variable
> order is not guaranteed anything, and real implementations choose the order by degree or by sampled cardinalities.

## Asides

> **Aside: why a graph database is not just a join index.** A relational engine can run all of the above: a recursive CTE for BFS, a
> self-join for triangles. The difference is the storage. An adjacency lookup in a B+tree is O(log n); in CSR it is O(1) and
> contiguous. A hop in Neo4j's documentation is described as "index-free adjacency", the same idea. Whether this matters depends on
> the depth: a one-hop query is the same in both, a six-hop query is where the constant factor of the hop compounds.

> **Aside: the frontier is the unit of parallelism.** Every BFS level can be processed in parallel by splitting the frontier, and
> the bottom-up level by splitting the vertex range. Ligra and GAP use exactly this. This crate is single-threaded so the
> counts stay deterministic.

> **Aside: why the property graph needs labels and types in the key.** A vertex label (`Person`) and relationship type (`KNOWS`)
> are the schema of the traversal. Sorting by type makes a typed hop a slice; without it the engine reads every edge and filters.
> The vertex label array exists in `Graph` but is not used by a query here; a pattern's first step (`MATCH (a:Person)`) would scan
> it.

## Real systems, mapped

| This crate | Real system | Notes |
|---|---|---|
| `Csr` with per-type sorted edges | Kuzu's CSR per relationship table; Neo4j's relationship groups by type | Neo4j groups a dense node's relationships by type and direction. |
| `typed_range` | Neo4j `Expand(All)` with a type filter; Kuzu extend | |
| `bfs_hybrid` | Ligra, GAP benchmark suite, Graph500 | Beamer's paper is the reference. |
| `shortest_path_bidir` | Neo4j `shortestPath()` | Neo4j documents a bidirectional breadth-first search for it; the details of its termination are UNVERIFIED here. |
| `Semantics::Trail` | Cypher variable-length relationships | Cypher forbids repeating a relationship within one pattern. |
| `Semantics::Walk` and `Simple` | GQL and SQL/PGQ path modes (`WALK`, `TRAIL`, `SIMPLE`, `ACYCLIC`) | The standard names the same three, plus `ACYCLIC`. |
| `chain_factorized` | Kuzu factorised processing | The CIDR 2023 paper describes it. |
| `triangles_wcoj` | Kuzu's worst-case optimal join, LogicBlox LeapFrog Triejoin, Umbra | Leapfrog Triejoin generalises the intersection to any number of sorted iterators. |

I could not read any of these systems' code from the build container, so the right-hand column states ideas from the papers and
documentation, not their source.

## Break it yourself

Make each change, run `cargo test --release -p cb-property-graph-traversal`, and see what fails. I made each and saw the failure listed.

| Change | Where | What fails |
|---|---|---|
| Typed slice ends before its own type: `t <= ty` to `t < ty` | `Csr::typed_range` | The layout test, typed BFS, and the path semantics tests. |
| Bottom-up assigns level + 1 | `bfs_hybrid` | The same-distances test and the power-law test. |
| Invert the switch: `m_f * alpha < unvisited` | `bfs_hybrid` | The power-law test (it never goes bottom-up, so no saving). |
| Dijkstra adds 1 per edge instead of the weight | `dijkstra` | The Bellman-Ford test. |
| A trail may reuse an edge (drop the check) | `dfs` | The self-loop test and the reference-count test. |
| A simple path may return to its start | `count_paths` | The self-loop, the reference-count and the complete-graph tests. |
| Factorised count adds 1 instead of the multiplicity | `chain_factorized` | Both chain tests. |
| The intersection plan binds `b` over every neighbour, not the higher ones | `triangles_wcoj` | The brute-force test and the hub test (triangles counted several times). |

One mutation I could not make a test fail: keeping the *first* meeting found in a level of the bidirectional search instead of the
shortest one. I wrote a 3,000-graph test aimed at it and it still passes with the mutation. I could not construct, by hand, a
graph where the two disagree either, so it may be that BFS levels make them equal; I kept the minimum because the argument for
correctness is simpler with it and cost nothing. I have not proved the two equivalent.

## Questions you should now be able to answer

1. Why is a hop in CSR one array index, and what does inserting an edge cost?
2. Why sort a vertex's edges by (type, destination), and what does a typed hop cost compared with scan-and-filter?
3. Why does the frontier of a BFS on a social graph make most reads wasted after two hops, and what does bottom-up do about it?
4. Why does direction-optimising BFS need the reverse CSR?
5. Why is bidirectional search faster, and why does it finish the whole level before returning?
6. For the edges 0→1, 1→2, 2→0, 0→2, 2→3, list the trails and the simple paths of length 3 from vertex 0.
7. Which of walk, trail and simple path can be counted without enumerating, and why?
8. A query asks for the distinct people within 4 hops. Which semantics should the engine use?
9. Why does factorisation turn a million rows into ten entries, and when can it not be used?
10. What is the AGM bound for the triangle query, and why can a binary join plan exceed it?
11. In the hub instance, why does ordering vertices by degree remove the wedges?
12. On the social graph the intersection plan is not faster. Why, and what does the worst-case guarantee buy?

## What this does not do

- **A query language.** There is no Cypher, no GQL, no planner. The operators are functions you call.
- **Updates.** The graph is immutable after `build`. A real store needs a mutable delta, deletes, and transactions (see `cb-mvcc-version-storage-gc` and
  `cb-cow-btree` for the mechanisms).
- **Properties.** An edge has a type and a weight; vertices have a label. There are no property maps, no predicate pushdown, and no
  property indexes.
- **Disk.** All arrays are in memory. A graph larger than memory needs a layout aligned to pages, as in Kuzu.
- **Parallelism.** One thread. Parallel BFS needs atomic visited flags or per-thread frontiers.
- **Other algorithms.** PageRank, connected components, community detection, and k-core are not here; they are iterations over the same CSR.
- **General worst-case-optimal joins.** The intersection plan is for the triangle, with a fixed variable order. Leapfrog Triejoin for
  arbitrary patterns, with an order chosen by the optimiser, is not built.
- **Early termination in the one-sided BFS.** Experiment 3 compares bidirectional search with a full BFS, not with one that stops at the target.
