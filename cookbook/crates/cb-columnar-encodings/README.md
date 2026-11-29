# cb-columnar-encodings

A tiny column store. A column is cut into blocks of 1024 values. Each block picks the cheapest of six encodings and
carries a zone map: its min, its max and whether it holds NULLs.

Queries run on the compressed form. A range predicate becomes a code range on a sorted dictionary, a comparison per
run on RLE, and a running sum on the deltas. The scan returns a selection vector of row ids, and a plain scan over the
raw column checks every one.

This was once a single 1,080-line example file. It is now a crate with one module per layer, so you can read the bit
packing, the encodings, the chooser and the segments one at a time. The behaviour and the checks are the same as
before. `src/lib.rs` keeps the original header: the six encodings, nulls, zone maps and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-columnar-encodings   # every check, then the size and scan-speed tables
cargo test --release -p cb-columnar-encodings  # the same checks, one test each, plus unit tests
```

The timings depend on your machine. They are printed, never asserted.

## Reading order

Each module uses only the modules above it.

| File | Stage |
|---|---|
| `src/bitpack.rs` | Zigzag, a bit writer that straddles words, and `Packed`: a fixed-width array with a range scan. |
| `src/encodings.rs` | PLAIN, RLE, DICT, FOR, DELTA and DELTA2: encode, decode, size, and scan on the encoded form. |
| `src/chooser.rs` | One pass of statistics and the exact size of each encoding; the smallest wins. |
| `src/segment.rs` | Blocks with zone maps and null bitmaps, and the segment scan that skips, accepts or scans a block. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks and the seed the binary starts from. |
| `src/checks/random.rs` | The seeded generator, nine column shapes, nullable columns and predicates. |
| `src/checks/round_trips.rs` | Bit-packing edge cases, round trips, exact estimates, encoded scan == plain scan. |
| `src/checks/dictionaries.rs` | Why the dictionary must be ordered, and bytes per value by data shape. |
| `src/checks/speed.rs` | Row against column layout, and scan speed with zone maps. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. The binary runs the
checks in a row on one generator, as the old file did, so its output is the same. Each test starts from the seed on
its own.

## What is public

Every layer is `pub(crate)`: visible to the other layers and the checks, not to the outside world. The public API is
`checks`: one function per check, the generator `Rng` and the `SEED` the binary uses.

The `Row` struct in `src/checks/speed.rs` has seven columns that are never read. That is the point of the layout demo:
a row store has to stream past them to sum one column. It carries an `allow(dead_code)` that says so.
