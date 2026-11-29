# cb-storage-models-nsm-dsm-pax

One table stored three ways, on real 4 KiB byte pages: a row store (NSM), a column store (DSM) and PAX, which keeps
the rows of a page together but gives each column its own minipage inside it. Every read of table bytes goes through
a meter, so the same query can be costed on each layout in pages, cache lines and bytes.

This was once a single 1,030-line example file. It is now a crate, with one module for each layout, so you can read
one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what each
layout stores where, what late materialisation is, and which layout must win which query.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-storage-models-nsm-dsm-pax   # run every check and print the cost tables
cargo test --release -p cb-storage-models-nsm-dsm-pax  # the same checks, one test each, plus unit tests
```

The rows and the queries are seeded, so two runs print exactly the same output.

## Reading order

Start with what the layouts share, then read the layouts.

| File | What it holds |
|---|---|
| `src/row.rs` | The table's values and rows, and the byte images the layouts store. |
| `src/meter.rs` | The meter every read goes through: distinct pages, distinct cache lines, bytes. |
| `src/layout.rs` | The `Layout` trait, the predicates a select takes, and the slotted page NSM and DSM store into. |
| `src/nsm.rs` | The row store: whole rows in slotted pages. |
| `src/dsm.rs` | The column store: one file of pages per column. |
| `src/pax.rs` | PAX: a minipage per column inside each page, with an optional per-page dictionary for `cat`. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/workload.rs` | The seeded rows, the six kinds of query, how each runs on a layout, and the `Vec<Row>` oracle. |
| `src/checks/mod.rs` | The checks: insert costs, 500 queries against the oracle, the expected winners, materialisation, dictionaries. |
| `src/main.rs` | The binary: runs the checks in order. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

The three layouts never use each other. Each is built on `row`, `meter` and `layout` only.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its tables. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They print
their tables as they go, exactly as the single file did.

Most checks need the four layouts built from the same 20,000 rows. `build_layouts` returns them as a `Lab`, and the
other checks take it. Each test builds its own.

## What is public

- `Nsm`, `Dsm` and `Pax`, behind the `Layout` trait, and `Pred` for a select.
- `Row` (with public fields, so you can store your own rows) and `Val`.
- `Meter`, with `pages`, `lines` and `bytes`: what a query touched.
- `PAGE`, `LINE` and `NCOLS`.
- `checks`, with `Lab` and `Costs`, which the binary and the tests need. Their insides stay private.
