# cb-search-engine

A small full-text search engine. It stores positional postings, compressed with delta and varint coding, in
immutable segments. It answers boolean, phrase and `*wildcard*` queries, and ranks the matches with BM25.

This was once a single 1,100-line example file. It is now a crate, with one module for each stage, so you can read one
stage at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what a
segment holds, the limits, why the postings shrink, and how a query runs.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-search-engine   # run every check, then print the sizes and four sample queries
cargo test --release -p cb-search-engine  # the same checks, one test each, plus unit tests
```

## Reading order

Read the modules in the order a document travels: into words, into postings, into a segment. Then follow a query:
parsed, evaluated over the segments, ranked.

| File | Stage |
|---|---|
| `src/text.rs` | The tokenizer, case folding for substring search, and the wildcard helpers. |
| `src/codec.rs` | Varints and gaps: how a posting list becomes a few bytes, and how decoding refuses bad bytes. |
| `src/segment.rs` | One immutable segment: postings per term, a trigram index, document lengths, and merging. |
| `src/query.rs` | The query language: the lexer, the recursive-descent parser and its errors. |
| `src/rank.rs` | BM25's settings, a hit with a deterministic order, and the top-k heap. |
| `src/index.rs` | The index: segments plus global statistics. Evaluation, phrases, wildcards, BM25 and search. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/corpus.rs` | A seeded generator, the vocabulary, random documents and random queries. |
| `src/checks/oracle.rs` | A brute-force matcher that shares no code with the index. |
| `src/checks/parts.rs` | BM25 on a hand-built corpus, the codec, and hostile input. |
| `src/checks/search.rs` | Whole searches against the oracle, segments and merging, and the demo. |
| `src/main.rs` | The binary: runs the checks in order and prints the report. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each uses only modules before it in the reading order. `text` and `codec` use nothing
else, `segment` uses both, `query` uses `text`, and `index` uses `codec`, `segment`, `query` and `rank`.

## Why the checks live in the library

The page tells readers to `cargo run` the project and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They
also reach inside the index (the parsed query tree, the segments, the raw codec), which only code inside the crate
can do.

The binary draws all its random input from one generator, in a fixed order, so its output is the same on every run.
Each test starts its own generator from the same seed instead. So a test sees other random queries than the binary,
but always the same ones.

## What is public

- `Index`, with `new`, `add_segment`, `merge_all`, `search`, `num_docs` and `posting_sizes`.
- `Bm25::new(k1, b)`, the ranking settings.
- `Ranked`, a hit, read through `doc()` and `score()`.
- `QueryError` and `MAX_TOKENS`, for queries that do not parse.
- `checks`, which the binary and the tests need.

The query tree (`Expr`), the segments and the codec stay inside the crate.
