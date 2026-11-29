# cb-metrics-prometheus-histograms-load-testing

Two halves of "how fast is my service, really?".

- **A small metrics library.** Counters, gauges, a fixed-bucket histogram that follows PromQL's quantile rule, and
  a log-bucketed sketch (the DDSketch idea) whose answer is within 1% of the true value. A registry caps the series
  per metric, and the Prometheus text format is written and parsed back.
- **A load-testing lab.** Queues on a virtual clock check Little's law and the M/M/c formulas. A planted two-second
  stall shows how a closed-loop tester hides it (coordinated omission), what back-filling recovers, and where the
  knee of a latency curve really is.

This was once a single 1,000-line example file. It is now a crate with one module per idea, so you can read the
instruments, the text format and the queues on their own. The behaviour and the checks are the same as before.
`src/lib.rs` keeps the original header: the metric types, the load generators, the queueing formulas and what to
try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-metrics-prometheus-histograms-load-testing   # every check, with its tables
cargo test --release -p cb-metrics-prometheus-histograms-load-testing  # the same checks, one test each, plus unit tests
```

The output is the same on every run. The datasets, the arrivals and the service times come from seeds, and the
clock is virtual. The one real-thread check counts exact totals, so timing cannot change it.

## Reading order

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list, the public API and the seeded generator. |
| `src/instruments.rs` | Counter, gauge, the fixed-bucket histogram and its quantile rule, and the sketch. |
| `src/exposition.rs` | The registry with its series cap, the text format with escaping, a strict parser, `increase`. |
| `src/queueing.rs` | FCFS queues, Little's law, Erlang C, the stalling service, the two testers, and the knee. |

Each module uses only the ones above it.

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/quantiles.rs` | The sketch's error bound and the histogram's bucket on 60 datasets, and the edge cases. |
| `src/checks/registry.rs` | Hostile label values, the series cap, eight threads, and the gauge that misses a burst. |
| `src/checks/load.rs` | M/M/c against theory, coordinated omission, and the load curves with their knee. |
| `src/main.rs` | The binary: runs the checks in order. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its tables. So the binary runs the checks, and the tests
run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They print as they go and
panic with the old message when something is wrong.

## What is public

- `Counter`, `Gauge`, `Histogram` and `Sketch`: the instruments, with the methods a server and a reader call.
- `Registry`, `expose_histogram`, `parse_exposition`, `increase` and `Labels`: the registry and the text format.
- `Job`, `serve_fcfs`, `erlang_c` and `mmc_mean_sojourn`: a queue to simulate, and the formulas to check it against.
- `checks`, which the binary and the tests call.

The load generators, the stalling service and the knee finder are crate-only. They take the crate's seeded
generator or the planted stall, and only the checks drive them.
