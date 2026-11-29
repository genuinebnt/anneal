# cb-typeahead-service

A type-ahead service: the backend of a search box that suggests as you type. A prefix trie answers "starts with",
a trigram index finds words inside words and repairs typos, one ranker merges both, an LRU cache keeps hot answers,
and writes change the index live. It runs behind axum on a loopback port.

This was once a single 2,000-line example file. It is now a crate, with one module for each part, so you can read
one part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
the request flow, why each piece is there, and its limits.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-typeahead-service   # run the six sections of checks and print their report
cargo test --release -p cb-typeahead-service  # the same sections, one test each, plus unit tests
```

Some lines of the report change from run to run: timings, the throughput of the two stores (and so which one is
chosen), latencies and a few counts from the concurrent section. Everything else is the same every time.

## Reading order

Read the parts in the order a query meets them. Each file uses only the files above it.

| File | Part |
|---|---|
| `src/text.rs` | Folding (case, accents, marks, spaces), edit distance, trigrams, and the match rule `class_of`. |
| `src/terms.rs` | The terms, their decayed popularity, and the one ranking order. |
| `src/trie.rs` | The prefix trie with the top K at every node, and the trigram inverted index. |
| `src/index.rs` | Everything under one generation number: the merged search, and the brute-force oracle. |
| `src/lru.rs` | The LRU cache, with targeted invalidation. |
| `src/clock.rs` | The injectable clock and the latency histogram. |
| `src/engine.rs` | The store (RwLock or snapshot swap), the generation-stamped cache, the serialised writer. |
| `src/http.rs` | The four axum routes, the request limits and a loopback server. |

The checks have their own folder. Each file is one section of the report.

| File | What it holds |
|---|---|
| `src/checks/generate.rs` | Seeded terms and queries, the curated dictionary, the `check` line printer. |
| `src/checks/blocks.rs` | 1. The building blocks, and four bugs that once got through. |
| `src/checks/oracle.rs` | 2. The engine against the oracle. 3. Cache invalidation under random writes. |
| `src/checks/stores.rs` | 4. RwLock against snapshot swap, under load. |
| `src/checks/service.rs` | 5. The HTTP transcript. |
| `src/checks/concurrency.rs` | 6. Eight clients against 300 writes, every answer replayed at its generation. |
| `tests/checks.rs` | One test for each section. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the project and read its report. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

Each section writes its lines to an `out` it is given. The binary passes stdout, so the report appears as it goes.
A test passes a `Vec<u8>` and then reads the report. Sections 2 to 6 share one seeded generator and one corpus of
5000 terms, so section 2 returns a `Corpus` that the later sections take.

## What is public

The public API is what a user of the service needs:

- `Engine` with `new`, `suggest`, `apply`, `epoch`, `term_count` and `metrics_text`; `StoreKind`, `Op`, `Answer`,
  `Hit`, `Kind` and `Applied` go with it.
- `serve`, `router` and `Http` put an engine behind HTTP.
- `Clock`, `ManualClock`, `SystemClock`, `normalize`, and the limits `K`, `MAX_TEXT_CHARS` and `MAX_BATCH`.
  `SystemClock` is the clock for real use. The demo and the checks use `ManualClock` instead, so every run is
  the same.
- `checks`, for the binary and the tests.

Everything else is `pub(crate)` or private: the trie, the trigram postings, the LRU and the store never leave the
crate.

## Dependencies

axum serves, reqwest is the client in the checks, serde and serde_json read and write the bodies, and tokio runs it
all. The versions and features are the cookbook workspace's own, trimmed to what this crate uses.
