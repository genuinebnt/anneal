# cb-timeseries-sketches-downsampling-anomaly

The analysis layer that sits on top of a time-series store. It draws a long series with few points, answers latency
percentiles from small sketches, smooths and forecasts, and raises alarms when a series shifts.

Each technique is checked against an oracle: exact quantiles, a separate formula, an O(n^2) dynamic program, or
a series built so that one model must win. Then the binary prints the measured numbers as tables.

This was once a single 1,300-line example file. It is now a crate with one module per technique, so you can read one
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what each
technique promises, and what it does not.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-timeseries-sketches-downsampling-anomaly   # run every check, then print the tables
cargo test --release -p cb-timeseries-sketches-downsampling-anomaly  # the same checks, one test each, plus unit tests
```

The output is the same on every run. All the data comes from one seeded generator.

## Reading order

Start with the techniques, in the order of the header.

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list and three small statistics (`median`, `mean`, `mae`) the techniques share. |
| `src/downsample.rs` | LTTB, min/max per bucket and every-nth, plus the two scores: reconstruction error and envelope coverage. |
| `src/ddsketch.rs` | DDSketch: log-spaced buckets, so every quantile is within a relative error. Exact merges and a bucket cap. |
| `src/tdigest.rs` | t-digest: centroids that stay small in the tails, so tail quantiles have a tiny rank error. |
| `src/smoothing.rs` | An EWMA for uneven sample times, decomposition-lite, Holt-Winters and the AR(1) fit. |
| `src/anomaly.rs` | Three detectors: the robust z-score, CUSUM and the EWMA control chart. |
| `src/changepoint.rs` | PELT, the quadratic dynamic program it must match, and binary segmentation. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call, and the seed. |
| `src/checks/rng.rs` | The seeded generator (xorshift64*, Box-Muller for Gaussians). |
| `src/checks/downsampling.rs` | LTTB's greedy rule against an oracle, lone spikes, and the downsampling table. |
| `src/checks/sketches.rs` | DDSketch and t-digest against exact quantiles, merged shards and the bucket cap. |
| `src/checks/smoothing.rs` | The EWMA's properties, decomposition-lite, and the forecasting table. |
| `src/checks/detectors.rs` | False alarms, detection delays and spike precision; PELT against the oracle and the true change points. |
| `src/main.rs` | The binary: runs the checks in order on one generator and prints what they return. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

The technique modules never use each other. They share only the statistics in `lib.rs`.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its tables. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each returns
the lines it reports, and the binary prints them.

The binary passes one generator through all nine checks, as the old file did, so its numbers match the old output.
Most tests start their own generator from the same seed instead. Their numbers differ, but the claims are the same.
One test replays the binary's run on one generator and pins some of the numbers it prints.

Some checks look inside a sketch: whether the merged buckets equal the single sketch's, whether the cap collapsed
anything, how many centroids are left. Those fields are `pub(crate)`, so only code inside the crate can read them.

## What is public

Only what the binary, the tests and a first-time reader need. The rest is `pub(crate)`: the checks reach it from
inside the crate.

- `lttb` and `minmax`: downsample a chart series.
- `DdSketch` and `TDigest`, with `new`, `add` and `quantile`, and `merge` for `DdSketch`. Their fields are private.
- `cusum_alarms` and `pelt`: alarm on a shift, and locate it.
- `median` and `mean`.
- `checks`, which the binary and the tests need.
