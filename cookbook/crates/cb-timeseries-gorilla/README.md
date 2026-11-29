# cb-timeseries-gorilla

Monitoring data is a stream of (timestamp, float) pairs. Timestamps come almost evenly spaced, and each value is
almost the previous one. Gorilla, the in-memory format Facebook described in 2015, turns both facts into bits: a
regular timestamp costs one bit, and an unchanged value costs one bit too.

This crate builds that format and three later ideas beside it: Chimp, Chimp128 and an Elf-style eraser. It also packs
integer columns with simple8b and string tag columns with a dictionary and run lengths. Then it proves every codec
lossless, bit for bit, on 3000 random series, and prints how many bits each one spends per sample.

This was once a single 1,250-line example file. It is now a crate with one module per layer, so you can read the bit
stream, the timestamps, each value codec and the chunk one at a time. The behaviour and the checks are the same as
before. `src/lib.rs` keeps the original header: every bit layout, the tests, what to read and what to try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-timeseries-gorilla   # every check, then the bits-per-sample table
cargo test --release -p cb-timeseries-gorilla  # the same checks, one test each, plus unit tests
```

## Reading order

Each module uses only the modules above it.

| File | Stage |
|---|---|
| `src/bits.rs` | `BitWriter` and `BitReader`: single bits, most significant first; reading past the end is `None`. |
| `src/timestamps.rs` | Delta-of-delta timestamps with four prefix-coded buckets and a 64-bit escape. |
| `src/values/mod.rs` | The `ValueCodec` trait and the `Codec` id the chunk header stores. |
| `src/values/gorilla.rs` | Gorilla XOR: one bit for "same", else the meaningful bits inside a zero window. |
| `src/values/chimp.rs` | Chimp (rounded leading zeros) and Chimp128 (a match among the last 128 values). |
| `src/values/elf.rs` | Erase the mantissa bits a short decimal does not need, then Gorilla XOR. |
| `src/chunk.rs` | The `GRL1` chunk: header, append-only policy, decoding with a check on the count. |
| `src/ints.rs` | Zigzag, simple8b words, and integer columns as deltas or deltas of deltas. |
| `src/tags.rs` | Varints and tag columns: a dictionary, then (index, run) pairs. |

The checks have their own folders.

| File | What it holds |
|---|---|
| `src/corpus/mod.rs` | The seeded generator and eleven kinds of series, from regular to random bits and i64 extremes. |
| `src/checks/codecs.rs` | Bit I/O and bucket sizes, 3000 series through every codec bit-exact, the chunk's policies. |
| `src/checks/columns.rs` | Simple8b at every width, zigzag, and the tag column. |
| `src/checks/table.rs` | The bits-per-sample table, with the paper's headline numbers asserted on it. |
| `src/checks/mod.rs` | The list of checks and the seed the binary starts from. |
| `tests/checks.rs` | One test for each check, and one that repeats the binary's run and pins its numbers. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

The binary threads one generator through the checks, as the old file did, so its output is the same. Each test
starts from the seed on its own. One more test runs the checks in the binary's order and pins the numbers they print,
so the exact run is still asserted under `cargo test`.

## What is public

Every layer is `pub(crate)`: visible to the other layers and the checks, not to the outside world. The public API is
`checks`: one function per check, the generator `Rng` and the `SEED` the binary uses.
