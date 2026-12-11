# cb-optimizer-calibration

A cost-based optimizer chooses among plans by estimating what each would cost and taking the cheapest. Two things can go wrong, and they look the
same from outside ("the planner picked a slow plan"):

1. **The constants are wrong.** The cost model says a random fetch costs 4 sequential reads (PostgreSQL's `random_page_cost` default, set when disks
   spun) and the machine's real ratio is closer to 1. Every plan that leans on random access is mispriced.
2. **The cardinalities are wrong.** The planner thinks a filter returns 13 rows and it returns 233. The cost of every plan is computed from that
   number, so a perfect model with perfect constants still chooses badly.

The cost-model chapters of the optimizer recipes in this cookbook cover the search (join order, Cascades) and the estimates. This crate covers the part
that connects an optimizer to reality: **measuring** the machine and the data, **fitting** the model to the measurements, and **judging** the result by how
much slower the chosen plan is than the best one (regret). The most useful thing it does is separate the two sources of error, because they are fixed with
different tools and one can hide the other.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-optimizer-calibration    # six experiments, ending in "all assertions passed" (about 2 seconds)
cargo test --release -p cb-optimizer-calibration   # 25 tests
```

## Reading order

| File | What it holds |
|---|---|
| `src/engine.rs` | Two tables, ten plans (2 access paths x 5 join algorithms), the instrumented executor (`run`, `execute`), `Counters`, true cardinalities (`truth`). |
| `src/model.rs` | `Stats` (histograms), `estimate`, `predict` (counters from estimated cardinalities), `Weights`, `choose`, the example hardware and default weights. |
| `src/fit.rs` | `fit_weights` (non-negative least squares on relative error), `spearman`, `mape`, `q_error`, `fit_alpha`. |
| `src/regret.rs` | `run_all` (every plan on a query), `regret`, `workload` (query generator). |
| `tests/calib.rs` | 25 tests. |

## Part 1: a cost model is a weight vector over counters

The query is `SELECT ... FROM r JOIN s ON r.k = s.k WHERE r.x BETWEEN a AND b AND r.y BETWEEN c AND d`. R has 6000 rows with indexes on `x`; S has 1500 rows
with an index on `k`. There are ten plans: scan R sequentially or through the `x` index, then join with a hash table built on R, a hash table built on
S, an index nested loop into S, a sort-merge, or a plain nested loop.

The executor counts what each plan does, as it does it:

| Counter | What it counts |
|---|---|
| `seq_tuples` | tuples read in a sequential scan |
| `index_entries` | entries walked in an index range |
| `heap_fetches` | tuples fetched by position (random access) |
| `pred_evals` | predicate evaluations |
| `hash_build`, `hash_probe` | inserts into and lookups in a hash table |
| `compares` | comparator calls in sorts, merge steps, and nested-loop comparisons |
| `index_probes` | descents into an index for one key |
| `output` | result rows |

These counts are properties of the algorithm and the data. They do not depend on the machine. The machine decides what each counter *costs*, and a **cost
model is a weight per counter**: `cost = weights . counters`. PostgreSQL's cost parameters (`seq_page_cost`, `random_page_cost`, `cpu_tuple_cost`,
`cpu_operator_cost`) are exactly this, with a smaller set of counters.

Before any fitting, there is a check that the structure is right: if the planner is told the *true* cardinalities, the counters it predicts for each plan
must equal the counters the executor measured. The test `counters_equal_predictions_when_cardinalities_are_exact` checks every feature of every plan on
60 queries, exactly, with one exception: sorting. `n log2 n` stands in for the comparator calls, and a test shows it is within 1.3x. If this fails, the
model is wrong in structure and no amount of fitting can help.

One query, all ten plans (experiment 1; `time` is the measured counters priced at the machine's true prices):

```
x in [300,340) and y in [300,360): true rows 233, independence estimate 13 (q-error 17.4)
plan                            seq     heap    hash compares   probes  time (us) default est
SeqScan+HashBuildR             7500        0    1733        0        0         42           11
SeqScan+IndexNL                6000      182       0        0      233         28            8
SeqScan+NestedLoop             7500        0       0   349500        0        896           19
IndexScan+HashBuildR           1500      233    1733        0        0         28           13
IndexScan+IndexNL                 0      415       0        0      233         13           10
IndexScan+NestedLoop           1500      233       0   349500        0        882           21
(six of the ten rows shown)
```

The nested loops do 349,500 comparisons, hundreds of times the work of the hash joins, and they are the worst plans by a wide margin. The best plan is
`IndexScan+IndexNL` at 13 us. The textbook default weights, applied to counters predicted from the independence estimate, rank `SeqScan+IndexNL` first, and
that plan is 28 us: twice as slow. The next parts fix the weights and then the estimates.

## Part 2: fitting the weights

Calibration is regression. Run a set of queries, record for each run its counter vector and its time, and find the weights that best explain the times:
minimise `sum_i (counters_i . w - time_i)^2` subject to `w >= 0`.

Two choices in `fit_weights` matter more than the algorithm.

* **Relative error.** Each row is divided by its own time. A plain least-squares fit is dominated by the longest-running measurements, here the nested
  loops at 900 us, and would ignore the plans at 13 us, which are the ones the planner needs to rank correctly. The test `fitting_is_relative_not_absolute` puts one
  enormous outlier among many small points.
* **Non-negativity.** A cost cannot be negative. With correlated counters, unconstrained least squares will happily give a hash probe a negative price and a
  hash build a huge one: it fits the training data and ranks plans nonsensically elsewhere. The solver is coordinate descent on the normal equations (each
  weight, in turn, set to its best value with the others fixed, clamped at zero), with columns scaled to unit length so no counter dominates by magnitude.

Experiment 2 gives each of 60 queries to all 10 plans (600 measurements) and adds 5% random noise to the times:

```
counter           true ns  fitted ns    error
seq_tuples           2.00       2.29    14.3%
index_entries        3.00       0.14   -95.3%
heap_fetches        14.00      16.54    18.1%
pred_evals           1.00       0.71   -28.5%
hash_build          20.00      19.59    -2.1%
hash_probe          10.00       9.67    -3.3%
compares             2.50       2.49    -0.5%
index_probes        25.00      22.66    -9.4%
output               5.00       6.28    25.6%
on 60 held-out queries: relative error of cost vs time: fitted 0.3%, default weights 63%
mean rank correlation between a query's plans by cost and by time: fitted 0.994, default 0.743
```

Read this table carefully, because it says two different things.

* **Predictions are excellent**: 0.3% error on queries the fit never saw, and the plan ordering nearly perfect (a rank correlation of 0.994, against 0.743 for the
  default weights). Mispriced constants are a real problem and calibration fixes them.
* **Individual weights are not all recovered.** `index_entries` is off by 95% and `output` by 26%. In an index scan, `index_entries`, `heap_fetches` and
  `pred_evals` are all *equal* to the number of rows in the `x` range, and the rows that pass both predicates are nearly all of them (the predicates are
  aligned), so a handful of counters rise and fall together. The data fixes what they cost *in total* and says little about how to split it.
  A test (`collinear_counters_fit_the_data_but_not_the_prices`) fits only the runs where this is worst: in-sample error under 3% and at least two prices far from the truth.
  Here the split did not matter: the same weights, on a table whose columns are independent, are within 1.0% of the true costs and give a regret of
  1.00x. It would matter if a plan used one of the entangled counters without the others.

**Calibrate on the wrong runs and the unseen counters get a zero price** (experiment 3). Fitting on hash-join runs only (240 of the 600):

```
counter           true ns  fitted ns
heap_fetches        14.00       0.00
compares             2.50       0.00
index_probes        25.00       0.00
hash_build          20.00      19.18
error on hash-join plans 0.0%, on the other plans 72%
```

No hash-join run performed a comparison or an index probe, so their prices stay at zero and a nested loop looks free. The fit is perfect on the kind of plan it saw
and 72% wrong on the rest. A calibration set needs *every counter exercised at varied sizes*, which is why the full set runs all ten plans over queries of widely different selectivity. (And index
entries took 17: the price of an index entry plus a heap fetch, because the two are always equal in those runs.)

## Part 3: fitting the cardinalities

The weights are fitted from *measured* counters, so cardinality errors play no part in them. At planning time the counters are predicted from *estimated*
cardinalities, and that is where `y` hugging `x` hurts. For `x in [300,340) and y in [300,360)` the planner multiplies `sel_x` (0.04) by `sel_y` (0.06),
expecting 0.24% of 6000, which is 13 rows, and 233 qualify: a **q-error** of 17 (`max(est/actual, actual/est)`, with each side at least one row).

`fit_alpha` learns from executed queries how correlated the predicates are. It estimates `sel_x * sel_y^alpha`, so `alpha = 1` is independence and `alpha = 0` says the
second predicate narrows nothing once the first is applied. It picks the `alpha` minimising the squared log error over the executed queries, by a grid
search over `[0, 1]`. This is the idea of DB2's LEO ("learning optimizer"): the executor reports actual cardinalities back, and the estimator learns from
them.

```
alpha fitted from 60 executed queries: 0.01 (1 = independent columns, 0 = the second predicate adds nothing)
independence   q-error on held-out queries: median 17.0, worst 43
learned alpha  q-error on held-out queries: median 1.0, worst 1
on a table whose columns really are independent, the fitted alpha is 1.00
```

On columns that really move together, the learned exponent removes the error on queries it never saw, and on independent columns it learns `1.00` and changes nothing.
The workload above is the easy case: every `y` range sits exactly on its `x` range. When it is mixed (60% aligned ranges, 40% unrelated ones):

```
mixed workload (60% aligned ranges, 40% unrelated): alpha 1.00; independence   q-error median 15.0
mixed workload (60% aligned ranges, 40% unrelated): alpha 0.57; learned alpha  q-error median 7.1
```

One number cannot describe correlation that depends on *which* ranges are asked about. It settles on 0.57, a compromise that is better than independence (median
7 against 15) and still wrong by a lot. Real systems use richer structures for this (multi-column and extended statistics, multi-dimensional histograms, per-query
feedback keyed on the predicate), and this recipe has only the single exponent.

## Part 4: regret, and which error costs more

The honest measure of a planner is not how close its estimates are but **regret**: the time of the plan it chose divided by the time of the best plan,
found by running every plan. A planner that picks the best plan with wrong estimates has regret 1.

Experiment 5 crosses three sets of constants with three sources of cardinalities. Each cell is the mean and worst slowdown of the chosen plan over 60 held-out
queries, and the share of queries on which the planner picked the best plan:

```
constants                  independence             learned alpha            exact cardinalities
default weights            1.20x / 2.4x / 52%       1.63x / 4.2x / 53%       1.58x / 3.8x / 55%
fitted weights             1.03x / 1.4x / 85%       1.00x / 1.0x / 98%       1.00x / 1.0x / 98%
true prices                1.03x / 1.4x / 87%       1.00x / 1.0x / 100%      1.00x / 1.0x / 100%
```

* **Fitted constants matter most.** Down the left column, calibration cuts the mean regret from 1.20x to 1.03x and the worst case from 2.4x to 1.4x. Fitted weights are
  within a rounding error of knowing the true prices (the last row).
* **Cardinalities matter when the constants are right.** With fitted weights, independence picks the best plan 85% of the time and learned or exact
  cardinalities 98%.
* **Fixing one error can make things worse.** With the *default* weights, replacing the independence estimate by the exact cardinalities raises the mean regret from 1.20x to **1.58x**. The
  defaults overrate some plans, and the underestimated row counts happened to steer the planner away from them. The two errors partly cancelled and removing one
  exposed the other. This is a known hazard of improving a cardinality estimator in a system whose cost constants were tuned against its old behaviour: it was a
  reason for upgrades that "regress" a few queries. (A test, `better_cardinalities_can_make_plans_worse_when_constants_are_wrong`, pins this result.)

The order of work follows: fit the constants, then improve the cardinalities, and measure regret after each step.

## Part 5: the same calibration on this machine's clock

Everything so far priced the counters with an assumed hardware. Experiment 6 uses real wall-clock time: each of 40 queries times each plan (median of 3 runs of `run`,
the executor with no result sorting), the weights are fitted, and a different 40 queries judge them. Typical output (it varies a little between runs and a lot
between machines):

```
counter           fitted ns      x seq  default x seq
seq_tuples             1.81        1.0            1.0
index_entries          0.00        0.0            2.0
heap_fetches           0.00        0.0           40.0
pred_evals             0.00        0.0            0.2
hash_build            16.37        9.0            2.0
hash_probe             7.10        3.9            1.0
compares               0.26        0.1            0.5
index_probes           0.00        0.0            4.0
output                29.38       16.2            1.0
on 40 held-out queries: relative error 23% fitted, 65% default
real-time regret with exact cardinalities: fitted weights 1.00x mean / 1.1x worst; default weights 4.27x mean / 13.3x worst
```

On this machine, with tables that fit in cache, a random fetch costs about the same as a sequential read (`heap_fetches` fitted at zero, against a
default 40x), a hash insert costs about nine sequential tuples (against 2), and comparisons are very cheap. With the default weights the planner's mean slowdown is
4.3x and its worst is 13x; with fitted weights the mean is 1.00x. These real-time ratios are the lesson, not the digits. Tables that do not fit in memory would show
a very different `heap_fetches`, which is why `random_page_cost` is a per-deployment knob.

## Asides

**What PostgreSQL's constants are.** `seq_page_cost = 1.0`, `random_page_cost = 4.0`, `cpu_tuple_cost = 0.01`, `cpu_operator_cost = 0.0025` are unitless weights on
page and tuple counters, as above. A commonly given reason for lowering `random_page_cost` to about 1.1 on SSDs is the effect shown here: a mispriced random fetch tips
the choice between an index scan and a sequential scan. (Defaults and advice from memory, UNVERIFIED against the current documentation.)

**Cache state is a hidden counter.** Whether a page is in memory changes the real cost of a fetch by orders of magnitude and is invisible to the plan. PostgreSQL's
`effective_cache_size` is a guess at it. A weights vector fitted on a warm machine is wrong on a cold one.

**Why not just measure the plans?** Because there are too many, and running a plan to learn it is bad is expensive. The model predicts plans never run; calibration
makes the model trustworthy enough to rely on, and regret on a sample of real queries (run all plans, offline) says whether it is.

**Cardinality feedback and drift.** A learned exponent describes the data it was fitted on. After the data changes, it describes the past; systems that learn
from execution need an invalidation rule. This recipe has none, and a learned `alpha` would have to be refit.

**Robust planning.** An alternative to better estimates is plans whose worst case is bounded: prefer the hash join whose cost grows gently over the nested loop that
is cheap only if the estimate is right. Regret over a range of plausible cardinalities, not at the point estimate, is how it is judged.

## Real systems, mapped

Everything in this table is from memory and **UNVERIFIED** against the sources, since the container reads only this repository.

| This recipe | In real systems |
|---|---|
| `Weights` over `Counters` | PostgreSQL's cost GUCs (`seq_page_cost`, `random_page_cost`, `cpu_tuple_cost`, `cpu_index_tuple_cost`, `cpu_operator_cost`); MySQL's `server_cost` and `engine_cost` tables. |
| `fit_weights` | Offline cost-model calibration: running micro-benchmarks and `EXPLAIN ANALYZE` over a workload and regressing. Research systems and some vendor tools do this; most deployments tune by hand. |
| `Stats::analyze` | `ANALYZE` and `pg_statistic`: histograms and most common values per column. |
| `Cards::Independence` | The default of nearly every optimizer: multiply the selectivities of ANDed predicates. |
| `fit_alpha` and a stored correction | DB2's LEO; Oracle's cardinality feedback and SQL plan directives; SQL Server's cardinality estimator changes; PostgreSQL's `CREATE STATISTICS` (extended statistics) states the correlation up front. |
| `regret` | The evaluation in Leis et al., "How Good Are Query Optimizers, Really?": run many plans for each query and compare the planner's choice to the best. |
| Not here | Multi-column histograms, sampling-based estimation, adaptive and re-optimizing execution, parameter sensitivity, memory and cache effects, parallel plans, and the join-order search. |

## Break it yourself

Each row is one edit to `src/`, then `cargo test --release --no-fail-fast`. Every edit was run and reverted (the files were diffed against a saved copy
afterwards). Four rows were first missed and then caught by tests added afterwards; they say so. One edit was removed because it turned out to be dead code.

| Edit | Tests that fail |
|---|---|
| Index nested loop does not count the fetch of the S row | 5: predicted counters, weight recovery, and three regret tests |
| An index scan does not count the entries it walks | 3 |
| A hash build is counted twice | `counters_equal_predictions_when_cardinalities_are_exact` |
| `predict` charges a sequential scan's predicates on the x-matching rows only | 3 |
| `predict` forgets the `ns` factor in the nested loop | 5 |
| `predict` charges a hash build on S by `n` | 4 |
| The sort-merge's merge steps are not counted | `a_sort_merge_counts_its_merge_steps` (added after this survived: the sort-comparison tolerance of 1.3x was too loose to see it) |
| The match fraction of the join is inverted | `estimated_join_output_follows_the_match_fraction` (added after this survived) |
| `choose` picks the most expensive plan | 4 |
| The non-negativity clamp is removed | `weights_are_never_negative` |
| The fit uses absolute instead of relative error | `exact_measurements_recover_the_weights` and `fitting_is_relative_not_absolute` |
| `fit_alpha` searches in the wrong direction | 3 |
| `q_error` loses its one-row floor | 2 |
| Rank ties are given positional ranks | `spearman_and_q_error_behave` (a both-sides-ties case was added after this survived) |
| `regret` charges the chosen plan at the planner's prices | 2 |
| `regret` takes the best plan at the planner's prices | `regret_equals_a_direct_computation` (added after this survived) |
| *Removed:* the `.min(sx)` cap in the cardinality estimate | It could never apply: `sel_y <= 1`, so `sel_x * sel_y^alpha <= sel_x` for any `alpha >= 0`. The mutation was equivalent, and the dead line is gone. |

## Questions you should now be able to answer

1. What does `random_page_cost = 4` claim, and how would you measure whether it is true on your machine?
2. Why is a cost model's fit judged on *relative* error, and why must the weights be non-negative?
3. A calibration run uses only hash joins. Which plans does the model then misprice, and in which direction?
4. Three counters always move together in your calibration data. What can the fit tell you about them, and what can't it?
5. The estimate for a filter is off by 17x. How does that change the cost of each plan, and why does it matter more near a plan's break-even point?
6. What does `alpha = 0.57` mean for a mixed workload, and why is one exponent the wrong tool for it?
7. You replace the cardinality estimator with a more accurate one and some queries get slower. Give two explanations, and say what you would measure.
8. Why is regret a better yardstick than the q-error of the estimates?

## What this does not do

* **A single query shape.** One two-table join with two filters, ten plans. No join-order search, aggregation, or subqueries.
* **In-memory tables.** There is no buffer pool and no cache state, so a "random fetch" is a cache access. The weights are for the machine and the data size, not in general.
* **Synthetic "hardware" for the deterministic parts.** The true prices in `hardware_weights` are chosen for the tests; the real-clock experiment is the only measurement of a real machine and is not asserted exactly.
* **Counters are a model.** Real operators have costs that depend on data layout, branch prediction, and cache behavior that no weights over these counters capture.
* **One correlation exponent.** No multi-column statistics, no per-predicate feedback store, no invalidation when data changes, no sampling.
* **Heuristic fitting.** Coordinate descent without a convergence proof for ill-conditioned data and no confidence intervals on the weights.
