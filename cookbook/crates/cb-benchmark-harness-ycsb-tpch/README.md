# cb-benchmark-harness-ycsb-tpch

Every database paper ends with a benchmark chart. Two benchmarks supply most of them: **YCSB** for key-value and NoSQL stores, **TPC-H**
for analytical engines. This crate rebuilds both small enough to read, and adds what a benchmark needs before its numbers mean
anything: a check that the database returned the right answer, a skew you can reason about, a load that does not hide stalls, and
results that were validated against a second implementation.

It is also an honest account of what these benchmarks cannot tell you. The numbers it prints are for two toy in-memory stores and a
single-threaded column scan on one machine. They illustrate the method. They are not YCSB or TPC-H results and must not be compared
with ones published by a vendor.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-benchmark-harness-ycsb-tpch    # the four sections below, ending in "all assertions passed"
cargo test --release -p cb-benchmark-harness-ycsb-tpch   # 20 tests
```

## Reading order

| File | What it holds |
|---|---|
| `src/ycsb.rs` | `Zipf` (YCSB's generator), `Dist`, `Workload` and `core_workload('A'..'F')`, `make_value` / `check_value`, `Store`, `run`, `lru_hit_rate`. |
| `src/sim.rs` | `closed_loop` and `open_loop` in virtual time. |
| `src/tpch.rs` | `generate`, `date`, and `q1`, `q3`, `q6` over column vectors. |
| `tests/ycsb.rs`, `tests/tpch.rs` | Distribution fit, runner checks with deliberately broken stores, queries against two references. |

## Part 1: YCSB

### The workloads

YCSB (Cooper et al., SoCC 2010) defines a table of 100-byte-ish records addressed by key and six core workloads, each a mix of
operations over a key distribution:

| | Read | Update | Insert | Scan | Read-modify-write | Distribution | Models |
|---|---|---|---|---|---|---|---|
| A | 50% | 50% | | | | zipfian | a session store |
| B | 95% | 5% | | | | zipfian | photo tagging |
| C | 100% | | | | | zipfian | a profile cache |
| D | 95% | | 5% | | | latest | status updates |
| E | | | 5% | 95% | | zipfian | threaded conversations |
| F | 50% | | | | 50% | zipfian | a user database |

`core_workload` holds the table, and a test draws 200,000 operations from each workload and requires every share to be within one
percentage point. Workload E scans a uniformly random number of keys from 1 to 100.

### The zipfian generator

A **zipfian** distribution gives key *i* (counting from 0) the probability 1/(i+1)^θ divided by a constant ζ that makes the
probabilities sum to 1. With θ = 0.99, as every YCSB workload uses, a few keys take most of the traffic. Drawing from it exactly would
need a table of a million cumulative sums. YCSB uses the closed form of Gray et al. (SIGMOD 1994), which draws in O(1):

```rust
let u = r.unit();                 // uniform in [0, 1)
let uz = u * self.zetan;          // zetan is the sum of 1/i^theta for i = 1..n
if uz < 1.0 { return 0; }                                    // the hottest key
if uz < 1.0 + 0.5f64.powf(self.theta) { return 1; }          // the second hottest
((self.items as f64) * (self.eta * u - self.eta + 1.0).powf(self.alpha)) as u64   // the rest, by inverting an integral
```

The first two keys are exact; the rest follow an integral approximation. The test draws two million values over 1,000 keys and compares
the frequency of key 0 with its exact probability (within 3%), key 1 (within 5%), and the cumulative share of the hottest 10 and 100
keys (within 5%).

**How skewed is it?** Over a million keys: the hottest key takes 6.5% of all operations, the hottest 1% of keys take 66%, and the
hottest 20% take 88%. This is why a zipfian benchmark flatters a cache and punishes a lock.

> **Aside: the "latest" distribution.** Workload D reads the newest records. The key is `newest - zipf`, so rank 0 is the record just
> inserted. The generator's item count grows with every insert; `Zipf::grow` extends the sum ζ with the new terms rather than recomputing
> it. A test checks that growing from 1,000 to 5,000 items gives the same distribution as building at 5,000, and that more than half
> the reads of workload D hit the newest hundred keys.

### Scrambling, and what it does to partitions

Plain zipfian makes keys 0, 1, 2... hot, so the hot keys sit next to each other. In a range-partitioned store that puts almost
all the traffic on one node. YCSB's usual default, **scrambled zipfian**, hashes each rank to a key so hot keys are spread.

Share of 400,000 reads on each of 8 equal key ranges (million keys):

| | p0 | p1 | p2 | p3 | p4 | p5 | p6 | p7 |
|---|---|---|---|---|---|---|---|---|
| zipfian | 84.8% | 5.0% | 3.0% | 2.1% | 1.6% | 1.4% | 1.1% | 1.0% |
| scrambled | 10.0% | 17.7% | 13.0% | 10.9% | 13.5% | 10.9% | 12.4% | 11.7% |
| uniform | 12.4% | 12.5% | 12.6% | 12.5% | 12.4% | 12.5% | 12.6% | 12.5% |

Scrambling removes the clustering but not the skew. The hottest key alone is 6.5% of the traffic, and it lands in whichever partition
the hash gives it (p1 here, at 17.7% against a fair share of 12.5%). A hash-partitioned store still has a hot node and a hot row;
only a range-partitioned one is rescued from the clustering. Two lessons follow: the result of a benchmark depends on whether your
partitioning matches its scrambling, and a database that survives YCSB's scrambled distribution may still fail on real skew, which
is often clustered by time or by tenant.

### What a cache sees

An LRU cache holding 1% of 100,000 keys, 400,000 reads:

| Distribution | Hit rate |
|---|---|
| uniform | 1.0% |
| zipfian | 49.9% |
| scrambled zipfian | 50.2% |
| hotspot (80% of traffic to 20% of keys) | 3.2% |

Under uniform keys the cache holds 1% of the data and answers 1% of the reads. Under zipfian, half the reads. Scrambling does not change
this, because a cache does not care where a hot key sits. The hotspot row is the surprise: 80% of traffic goes to 20,000 keys and
the cache holds 1,000 of them, so it catches about 0.8 × 5% = 4%. The test shows the other side: a cache of 25,000 entries, which
fits the hot set, reaches between 60% and 80% (it cannot reach 80% because of the cold start and the cold 20%).

So "database X does 500,000 reads/s on YCSB-C" depends on the distribution as much as on database X. A store with a cache measured
under zipfian and one without measured under uniform are not comparable.

### The runner verifies

`run` plays a stream of operations against a `Store` and keeps its own model of what the store should contain (the version of every key).
A value is `make_value(key, version)`: the key, the version, and the remaining bytes derived from both, so `check_value` can tell a wrong key,
a stale version, a truncated value and a flipped bit apart (the test flips every byte in turn). Reads are checked against the model; scans
must return consecutive keys; read-modify-write must read the version it then replaces.

A benchmark that does not check answers measures how fast the database can return garbage. YCSB has an option for this (as I recall
it is called `dataintegrity`, and it is off by default, which I have not verified), and the published numbers rarely use it. The test
`the_runner_catches_stores_that_return_wrong_answers` runs workload A against three deliberately broken stores. One
acknowledges every 50th write and drops it, one returns the neighbouring key's value on every 50th read, one flips a byte of every
50th read. Each is caught (over 20 wrong answers out of 20,000 operations).

> **Aside: a run must start from the loaded state.** When I first wrote the demo, workload B ran against the store left by workload
> A, and the runner reported 325,587 wrong reads out of 950,000. The store was right and the runner's model (every version 0) was
> stale. A harness that does not reset state between workloads compares each run with the history of the previous one; the demo
> now rebuilds both stores for each workload.

### Measured here

One thread, 1,000,000 records and operations, `BTreeMap` and `HashMap` stores with an in-memory clone per read (so these are numbers
about the harness and the standard library, not about a database):

| wl | store | ops/s | read p50 | read p99 | write p99 | verified |
|---|---|---|---|---|---|---|
| A | btree | 650,000 | 0.7 µs | 1.5 µs | 2.5 µs | 499,016 |
| A | hash | 760,000 | 0.4 µs | 1.1 µs | 2.0 µs | 499,016 |
| C | btree | 760,000 | 0.4 µs | 1.2 µs | | 1,000,000 |
| C | hash | 880,000 | 0.2 µs | 0.9 µs | | 1,000,000 |
| E | btree | 770,000 | | | 1.2 µs | 950,205 |
| E | hash | n/a | | | 1.2 µs | 0 (950,205 scans unsupported) |
| F | btree | 580,000 | 0.5 µs | 1.2 µs | 2.0 µs | 1,000,000 |

Throughput moves 10% between runs, so read the shape and not the digits: the hash store is faster on point operations and cannot do
workload E at all. The `n/a` matters: an unsupported scan costs nothing, and the first version of the demo printed 8.3 million ops/s for it.
A harness must report "not supported" and not a fast number.

## Part 2: coordinated omission

A closed-loop load generator sends the next request when the previous reply arrives. If the server stalls for a second, the generator
is stalled with it and records one slow request, though in a real service a thousand requests would have queued behind it. The
numbers look healthy because the measurement waits when the system waits. This is **coordinated omission** (Gil Tene). An
open-loop generator sends at a fixed rate whatever happens, and measures latency from when each request was *due*.

`sim.rs` runs both in virtual time (no sleeping, so it is exact and repeatable). 10,000 requests are meant to be 1 ms apart, each takes
0.1 ms, and request 5,000 takes one second:

| | p50 | p99 | p99.9 | max |
|---|---|---|---|---|
| closed loop | 100 µs | 100 µs | 100 µs | 1000 ms |
| open loop | 100 µs | 923 ms | 1000 ms | 1000 ms |

The closed loop reports a 100 µs p99 for a service that was down for a second. The open loop sees the roughly 1,000 requests that
were due during the stall, each charged the time it waited. (The recorded values are rounded to the histogram's 3% buckets.)

`cb-perf-measure` (which supplies the histogram) has the same experiment against a real clock, and
`cb-metrics-prometheus-histograms-load-testing` covers queueing theory. This recipe's point is narrower: for a database benchmark, the
harness that reports throughput and percentiles must say which loop it is.

## Part 3: TPC-H

TPC-H models a wholesale supplier with eight tables and 22 queries. The three here are the ones that stress different things.

| Query | What it is | Stresses |
|---|---|---|
| Q1 | scan nearly all of `lineitem`, group into four groups, eight aggregates | scan bandwidth, aggregation, expression evaluation |
| Q3 | `customer` ⋈ `orders` ⋈ `lineitem`, group by order, top 10 | join order, hash tables, selectivity |
| Q6 | scan `lineitem` with four predicates, one sum | filter speed, zone maps |

### The generator, and what it is not

`generate(sf, seed)` follows the shape of the specification: scale factor 1 is 150,000 customers, 1,500,000 orders and about
six million line items (one to seven per order); order dates are uniform from 1992-01-01 to 1998-08-02; a line ships 1 to 121 days
after its order and is received 1 to 30 days after that; a line's status is `F` (final) if it shipped by 1995-06-17 and `O` otherwise;
its return flag is `N` if it was not yet received, and `A` or `R` otherwise. The tests check the order of the dates, the one-to-seven
line items, the key ranges, and that a returned line is always final. Other columns are my own uniform choices. I wrote this from
memory of the specification and did not check it against `dbgen`, so selectivities will be close to the real ones and not equal them.

Money is integer cents, discount and tax are integer percent, and sums are `i128`, so every total is exact and comparisons between implementations
are equalities and not "within a tolerance". This is also why the tests can say a query is *right*: floating-point sums depend on
the order of addition.

At scale factor 0.1 (15,000 customers, 150,000 orders, 599,729 line items, generated in 12 ms), Q1 gives the four groups of the real
benchmark (A/F, N/F, N/O, R/F) with the shape the specification describes: N/F is tiny (3,929 rows: shipped before the cutoff and
not yet received), the average quantity is 25.5, the average discount 5%.

### Q6, a filter and a sum

```rust
for i in 0..l.shipdate.len() {
    if l.shipdate[i] >= lo && l.shipdate[i] < hi && (5..=7).contains(&l.discount[i]) && l.quantity[i] < 24 {
        sum += l.price[i] as i128 * l.discount[i] as i128;
    }
}
```

Each row costs five comparisons: two on the date, two on the discount and one on the quantity. A test that builds seven rows on the edges (the first and last day, discounts 4 and 8, quantity 24,
one day early, the exclusive end date) checks every boundary: the first version of the suite compared only with a reference on random data,
and boundaries that random data rarely hits slip through that.

### Q3, a join, and why the order of the build matters

```rust
// customers that qualify  ->  orders whose customer qualifies and whose date passes (hash table)  ->  scan lineitem once, probe
for i in 0..o.custkey.len() {
    if o.orderdate[i] < day && t.customer.segment[o.custkey[i] as usize - 1] == building {
        good_orders.insert(i as u32 + 1, (o.orderdate[i], o.shippriority[i]));
    }
}
```

The plan starts from the most selective side (one customer segment in five, and about half of the orders), builds a hash table on
the orders that survive, then streams the biggest table past it once. The reverse (build on `lineitem`) would hash 600,000 rows to look up
a few thousand. Leis et al. (VLDB 2015, "How Good Are Query Optimizers, Really?") showed that the join order is the part of the plan
where engines differ most, and Q3 is the smallest query where it matters.

### Two references

1. **A row-wise reference in the tests.** Q1 aggregates a `Vec<Line>` into a `BTreeMap`. Q6 is a filter over structs. Q3 uses a nested
   loop: for every qualifying order it scans every line item. Different data layout, different algorithm, no hash join, so a mistake
   in the engine's plan cannot be repeated in the reference.
2. **The tiny SQL engine** (`cb-tiny-sql-engine`) for Q1 and Q6. It has one GROUP BY column and aggregates over plain columns, so the test loads derived
   columns (`price*(100-discount)`, the charge, `price*discount`) and a combined flag-and-status column, then runs `SELECT ... WHERE ship <= X
   GROUP BY fs`. This checks the filtering, grouping and summing by a second implementation with its own code path. It does
   not check the arithmetic, which the test supplies. Q3 cannot be checked this way because the engine has no join.

Neither is the official answer set. The specification publishes expected results for scale factor 1 with the default parameters; I
could not read them from the build container, so a correct run on `dbgen` data is not shown here.

### Measured here, and the geometric mean

Best of 7 runs, single thread, scale factor 0.1: Q1 2.4 ms, Q3 4.9 ms, Q6 1.0 ms; geometric mean 2.3 ms. TPC-H's power metric uses a geometric mean
of query times because a mean of times lets the one slow query decide, and a geometric mean makes a 2× win on any query count the same.
Q6 touches four of the lineitem columns and no join, so it should be the fastest, and it is.

Do not read these as a ranking of anything. They are one thread, hot cache (every run reads the same memory), no I/O, no concurrent users,
generated data, and a hand-written plan. A TPC-H result is a **report**: power and throughput runs, refresh streams, a price/performance
figure and a disclosure of the configuration, and the benchmark rules prohibit calling anything else a TPC-H result. This crate
says "TPC-H-like" for that reason.

## Asides

> **Aside: why best-of-N for a scan and percentiles for a request.** A scan has a deterministic cost plus noise that only adds
> (interrupts, a cold cache, another process). The minimum over several runs estimates the cost with the noise removed. A request has a
> distribution that is itself the result, because the p99 is what a user sees. Take the minimum of repeated scans; report the percentiles of requests;
> do not swap them.

> **Aside: the three things a benchmark controls.** A benchmark fixes the data (size, skew, order), the operations (the mix,
> the parameters) and the load (closed or open, how many clients). Each of those is a lever. YCSB makes the operations and skew
> explicit and leaves the load to you; TPC-H fixes the data and queries and leaves the engine free. Many published comparisons change a
> lever the reader does not notice: a warm cache, a different data size, a different isolation level, a different durability setting.

> **Aside: durability is a benchmark parameter.** A key-value store that acknowledges a write after the OS buffer cache and one that
> waits for `fsync` are not doing the same work. The toy stores here do no I/O at all, which is the extreme. A real YCSB comparison must
> state the sync setting.

## Real systems, mapped

| This crate | Real system | Notes |
|---|---|---|
| `Zipf`, `Dist`, `core_workload` | YCSB `ZipfianGenerator`, `ScrambledZipfianGenerator`, `SkewedLatestGenerator`, the `workloads/workloada`..`f` files | The scrambled generator in YCSB hashes a rank from a fixed large item count; here the hash is applied to a rank over the real key count. |
| `Store` | YCSB `DB` interface and its bindings (RocksDB, Cassandra, MongoDB, DynamoDB, TiKV...) | |
| `run`, `Report` | YCSB client threads, measurements and exporters | YCSB uses many client threads and reports through histograms; this runner is single-threaded and verifies. |
| `open_loop` | YCSB's `-target` throttle, wrk2, and the HdrHistogram correction | Throttling alone does not fix omission unless latency is taken from the intended send time. |
| `generate`, `q1`, `q3`, `q6` | `dbgen`, `qgen` and the 22 queries | The official tools produce the specified data and the validated answers. |
| geometric mean | TPC-H power metric | The official metric also folds in the scale factor and two refresh functions. |

I could not read YCSB's or `dbgen`'s source from the container; the table comes from the papers and the specification as I remember them.

## Break it yourself

Make each change, run `cargo test --release -p cb-benchmark-harness-ycsb-tpch`, and see what fails. I made each and saw the failure listed.

| Change | Where | What fails |
|---|---|---|
| The runner accepts any version of a value (`Some(_)`) | `run` | `the_runner_catches_stores_that_return_wrong_answers` (dropped writes go unnoticed). |
| `check_value` stops checking the contents | `check_value` | `values_say_who_they_are` and the broken-store test. |
| Scrambling without the hash | `Workload::key` | The partition-spread test (the first partition takes most of the load). |
| The LRU keeps the old tick of a key it just hit | `lru_hit_rate` | The cache test (the hit rate drifts out of range). |
| Q1's charge uses `100 - tax` | `q1` | The row-wise and the SQL checks. |
| Q6's discount range is half-open | `q6` | The row-wise and the SQL checks, and the boundary test. |
| Q3 uses `>=` for the ship date, or `<=` for the order date | `q3` | The boundary test only. The random-data reference never hit the edge, which is why that test exists. |
| A month shift in the date arithmetic | `date` | The date test. |
| The open loop ignores queueing (`start = due`) | `open_loop` | The stall test. |

One mutation went unnoticed and I left it: changing `0.5f64.powf(self.theta)` to `0.5` in the zipf generator. It shifts the probability of key 1
by under 1% of its value, which two million samples cannot resolve. The mutation matters in principle (the real generator is a
particular approximation), and a test strong enough to see it would need a hundred times more samples, so I left it out.

## Questions you should now be able to answer

1. What does a zipfian distribution with θ = 0.99 do to the hottest 1% of keys, and what does that do to a cache of 1%?
2. Why do the hot keys cluster under plain zipfian, and what does scrambling fix and not fix?
3. Why does the hotspot distribution give a cache of 1% of the keys a 3% hit rate when 80% of the traffic is hot?
4. What is wrong with comparing a store measured under uniform keys with one measured under zipfian?
5. Why must a benchmark runner check the values it reads? Name three bugs the checker here catches.
6. A one-second stall appears as one slow request in a closed-loop run. Why, and how does an open loop measure it?
7. Why report "n/a" for an unsupported operation and not zero or a fast number?
8. Why does the TPC-H-like generator use integer cents, and what does that make possible in a test?
9. Why does Q3's plan hash the orders and stream `lineitem`, and not the reverse?
10. Why does TPC-H use a geometric mean?
11. Which three levers does a benchmark control, and which does YCSB leave to you?
12. What makes a number from this crate not a TPC-H result?

## What this does not do

- **Multiple threads or clients.** One thread. A real YCSB client runs many, and contention and queueing are what concurrent benchmarks measure.
- **A real database.** The stores are `BTreeMap` and `HashMap`. There is no network, no disk, no durability setting, no replication.
- **The official data or answers.** Not `dbgen`, no validated answer set, 3 of the 22 queries, no refresh functions, no throughput test.
- **Multi-table schema fidelity.** Part, supplier, partsupp, nation and region are missing, so the queries that need them (most of the 22) are absent.
- **Cold-cache and I/O effects.** Every run is on warm memory. A larger-than-memory TPC-H run measures the buffer pool and the disk, not the executor.
- **Other benchmarks.** TPC-C and its relatives (OLTP with transactions), TPC-DS, JOB, LinkBench, and sysbench are not here.
- **Statistics.** Best-of-7 and a geometric mean. No confidence intervals, no outlier policy, no regression detection (see `cb-perf-measure`).
