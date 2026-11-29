# cb-hash-and-bitmap-indexes

Two kinds of index a B+tree is not. Part A is the dynamic hash indexes of disk-based databases: extendible hashing
and linear hashing, which grow one bucket at a time instead of rebuilding. Part B is bitmap indexes: one bitmap per
value of a column, compressed WAH-style, combined with AND, OR and NOT without decompressing them.

This was once a single 1,040-line example file. It is now a crate, with one module for each index, so you can read
one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: how each
index works, what the checks prove, and when to use which index.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-hash-and-bitmap-indexes   # run every check and print the statistics and the size table
cargo test --release -p cb-hash-and-bitmap-indexes  # the same checks, one test each, plus unit tests
```

The binary passes one seeded generator from check to check, as the single file did, so it prints the same numbers
every run.

## Reading order

Part A, then part B.

| File | What it holds |
|---|---|
| `src/lib.rs` | `DynHash`, the trait both hash indexes implement, the hash function and the seeded generator. |
| `src/extendible.rs` | Extendible hashing: a directory of 2^g slots; a full bucket splits, and the directory doubles when it must. |
| `src/linear.rs` | Linear hashing: no directory; a split pointer walks the buckets in order as the load factor rises. |
| `src/wah.rs` | WAH compressed bitmaps: literal and fill words, and AND/OR/NOT that walk two compressed streams at once. |
| `src/bitmap_index.rs` | Equality- and range-encoded bitmap indexes over a table, and the boolean query tree they answer. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/hash.rs` | Both hash indexes against `HashMap` over 30,000 operations, then their growth to 50,000 keys. |
| `src/checks/bitmaps.rs` | WAH against plain position lists, 500 random queries against a table scan, and the compression table. |
| `src/main.rs` | The binary: runs the checks in order with one generator. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

Part A and part B never use each other. Within part B, `bitmap_index.rs` is built on `wah.rs`.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its numbers. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They print
their lines as they go, exactly as the single file did.

Each check takes the generator as an argument. The binary hands the same one down the line. Each test starts its own
from `SEED`, so its data differ from the binary's, and every assertion has to hold anyway.

## What is public

- `DynHash`, `Extendible` and `Linear`: two hash indexes behind one trait, with their constructors.
- `Wah`: build a compressed bitmap from positions, combine bitmaps, count them, list their positions.
- `Rng`, `SEED` and `checks`, which the binary and the tests need.

The bitmap index types and the split and merge counters stay inside the crate. Only the checks read them.
