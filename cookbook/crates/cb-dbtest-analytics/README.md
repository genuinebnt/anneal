# cb-dbtest-analytics

How to test a file format and the reader that skips work: the Parquet-like writer, reader and RLE/bit-packing codec of
`cb-parquet-arrow-format`. The same shapes test any on-disk page layout, wire protocol or serialization.

## Run it

From the `cookbook/` folder:

```sh
cargo test --release -p cb-dbtest-analytics -- --nocapture      # prints the fuzz tallies; about 6 seconds
```

The bit-flip tests start a child process per trial (see below); they need the test binary to be re-runnable, which `cargo test` provides.

## Reading order

| File | Shape |
|---|---|
| `src/lib.rs` | Generators for tables full of awkward values, sized on page and row-group boundaries; `same_table` compares floats by bit pattern. |
| `tests/roundtrip.rs` | `read(write(t)) == t`, determinism, and a size property of dictionaries. |
| `tests/codec_laws.rs` | Round trip at every width and length, size laws, golden bytes from the specification, garbage input, one hang (fixed). |
| `tests/pushdown.rs` | Skipping must never change an answer; the oracle is a full scan filtered by hand. |
| `tests/hostile_bytes.rs` | Truncation at every byte, bit flips in a child process per trial, files written by pyarrow. |

## Five promises of a file format

### 1. Round trip, at the boundaries

`decode(encode(x)) == x`, for the x that break encoders. The generator picks row counts of 0, 1, 2, page-1, page, page+1, group-1,
group, group+1, two groups and a bit, with a page of 7 rows and a row group of 21, because the bug is always in the last partial chunk. Values: the
extremes of each integer type, `0.0` and `-0.0`, infinities, NaN, the empty string, multi-byte text, columns with 0%, 10% and 60% NULLs,
a column of only NULLs, and a column of long runs. Three dictionary policies. 198 cases, all compared **by bit pattern** for floats: `-0.0 == 0.0` and
`NaN != NaN` in a comparison, and a test that used `==` would hide a writer that turned `-0.0` into `0.0` and fail on every NaN.

Two more properties without a model: writing is **deterministic** (same table, same options, the same bytes: a file you cannot diff
or cache is a file you cannot test), and layout options change the bytes and never the rows.

### 2. Laws of the codec

An encoding has laws beyond the round trip:

- `bit_width` is the smallest width holding the maximum: exact for `2^w - 1` and `2^w` at every `w`.
- A run costs O(1) bytes: a million copies of a value take at most 3 more bytes than a hundred.
- Without runs, the size is within 2% plus 8 bytes of the information content `n * width / 8`, and never below it. (A lower bound too: a
  codec that "compresses" below the entropy has lost data.)
- **Golden bytes.** The first vector is the worked example in the Parquet format specification (eight 3-bit values: `0x03 0x88 0xC6 0xFA`);
  the second is a run; the third was worked out by hand. Round trips cannot see an encoder that picks a different valid encoding; bytes can.
  See the mutation table: an off-by-one in the run threshold survived every round-trip test and was caught only by the third vector.

### 3. Pushdown must not change answers

Skipping row groups by min/max, pages by dictionary, and rows by filtering is an optimization, and optimizations are where wrong answers
come from. 150 random tables times 25 random conjunctions of one or two predicates, each compared with "scan everything, filter by hand".
The oracle's comparison is written again in the test (`keeps`), not borrowed from the reader. Literals are chosen to sit on the edge: an actual
value from the column (so `=` hits and ranges end exactly on a group's min or max), or the extremes of the type. Then two guards against a vacuous
test: more than 10% of the scans must have skipped something (soundness with no skipping tests nothing), and on clustered data the counters must show
at least 18 of 20 groups skipped, against at most 2 on shuffled data. Efficiency is asserted as a **counter**, never as a time.

NaN gets its own test: it has no order, so it matches nothing and must not become a group's min or max.

### 4. Hostile bytes

Everything read from disk is untrusted. Three campaigns:

- **Truncation at every byte** of a 100-row file: never a panic; and a file missing its tail never opens as complete. Passes.
- **Garbage into the codec**: 5,000 random buffers at widths 1 to 32: error or value, never a panic. Passes.
- **Bit flips**, 3,000 trials each in the page data and in the footer. Result, from this run:

  | Region | Rejected | Read without error | Panicked |
  |---|---|---|---|
  | Page data | 1,914 | 1,071 | 15 |
  | Footer | 2,191 | 802 | 7 |

  The 1,071 are silent corruption (no page checksums here; real Parquet's are optional). The first run found 22 panics: a flipped
  length reaching `Vec::with_capacity` (capacity overflow), a slice index in the RLE decoder, and sums of untrusted lengths that
  overflow. All of them are now fixed (lengths checked against the buffer, counts capped, sizes and offsets rejected if negative,
  structure nesting bounded) and the tests assert **zero panics and zero kills** over 4,000 flips in each region.

  **One more finding, found by accident**: with a bit-packed header whose group count is huge and a bit width of **0**, the decoder looped
  `groups * 8` times doing nothing, a hang from a 7-byte input. It is fixed (the loop is capped by the values still wanted) and
  `width_zero_with_a_huge_bit_packed_header_returns_promptly` runs it on a thread and asserts it returns within a second.
  A footer nested 5,000 structures deep, which would overflow the stack, is also rejected (`deeply_nested_footer_is_rejected_not_a_stack_overflow`).

  What the fix still does not give: a reader can be told a page holds 16 million values with a few bytes of run-length data, so memory use
  is bounded by a cap (`MAX_PAGE_VALUES`), not by the file size.

**Why a child process per trial.** The first version of the flip test ran in-process with `catch_unwind` and was killed by the operating system for using
too much memory: a flipped length asked for gigabytes, and Rust **aborts** on allocation failure, which no `catch_unwind` can catch. So each trial now runs
in a child (the test binary, re-run on one test, with `RLIMIT_AS` of 2 GiB), and the parent classifies how the child ended: clean exit, panic (exit 101),
abort or signal. This is what a fuzzer's fork server does. Any fuzz test of a parser that allocates from lengths needs it.

### 5. Files another implementation wrote

The best oracle for a format is a reference implementation's output, not your reading of the spec. Two files written by pyarrow (checked in by
`cb-parquet-arrow-format`, with the script that makes them) are read back and compared with the table they were made from. The Apache `parquet-testing`
repository exists for this: every implementation reads the same set of files, including deliberately malformed ones (from memory, UNVERIFIED).

## Break it yourself (mutation results)

| Change | Where | Caught by |
|---|---|---|
| `x <= v` prunes a group whose min equals `v` | `Predicate::may_match` | the pushdown oracle test |
| `x >= v` prunes a group whose max equals `v` | `may_match` | the pushdown oracle test |
| `=` needs `v` strictly inside the group's range | `may_match` | the pushdown oracle test |
| Writer computes the minimum as the maximum | `column_stats` | the pushdown oracle test and the clustered-counter test |
| Literal not topped up to a group of 8 before an RLE run | `rle::encode` | round trips, pushdown, determinism |
| Group count `len / 8 + 1` instead of `ceil(len / 8)` | `rle::encode` | the round trip |
| RLE threshold `>= 7` instead of `>= 8` after the fill | `rle::encode` | **only the golden bytes** (the output is valid and decodes; it is just a different encoding) |
| Writer keeps min/max for a group containing NaN | `column_stats` | **survived, and it is an equivalent mutant**: NaN matches nothing, so min/max of the other values prune soundly |

## Real systems, mapped (from memory, UNVERIFIED)

| Idea here | In real systems |
|---|---|
| Shared files every implementation must read | Apache `parquet-testing` (including a `bad_data` directory of malformed files). |
| Cross-implementation checks | Arrow's integration tests exchange data between the C++, Java, Rust, Go and other implementations. |
| Fuzzing a file reader | OSS-Fuzz runs libFuzzer on Arrow and Parquet readers; SQLite's `dbsqlfuzz` mutates database files; most fuzzing bugs in readers are "length trusted before it is checked". |
| Pushdown soundness | DuckDB and Spark tests compare results with and without filter pushdown and statistics. |
| Deterministic writers | Reproducible builds of data files, content-addressed storage and table formats (Delta, Iceberg) all rely on it. |

## Questions you should now be able to answer

1. Why compare floats by bit pattern in a round-trip test?
2. Why do row counts of page-1, page and page+1 find more bugs than 1,000 random row counts?
3. What does a codec's size law catch that a round trip cannot?
4. What is the oracle for predicate pushdown, and why must the comparison be written again in the test?
5. Why assert that the test skipped something, as well as that answers match?
6. Why does a fuzz test of a parser run each trial in a child process? What does Rust do when an allocation fails?
7. What is a characterization test? These bugs were pinned by one first and fixed later: what did the failing test tell you when the fix landed?
8. Why did one mutant survive even though it changes the output, and which kind of test kills it?

## What this does not do

- No compression codecs, no nested types, no page checksums: the format here has none.
- No coverage-guided fuzzer: `cargo-fuzz` would find the same classes faster. Fork-per-trial random mutation is the dependency-free version.
- No test against a live pyarrow: `cb-parquet-arrow-format` has that one (skipped when pyarrow is missing). Here only the checked-in files are used.
