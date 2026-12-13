# cb-parquet-arrow-format

Parquet written and read from the bytes up, and the Arrow arrays it decodes into. No Parquet library is used: the Thrift
metadata encoding, the RLE/bit-packing hybrid, dictionary pages, data pages, statistics and the footer are all in this crate,
and the files interoperate. Files written here are read by pyarrow 26; files written by pyarrow (checked in under
`tests/fixtures`) are read here.

After this recipe you should be able to answer, with numbers, why a columnar file lets a query read two percent of the bytes, what
the "statistics" and "dictionary" in a query plan really are, and where a Parquet reader spends its first and its last I/O.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-parquet-arrow-format     # anatomy of a file, then four scans with their byte counts
cargo test --release -p cb-parquet-arrow-format    # 30 tests; the pyarrow check is skipped without pyarrow
PYARROW_PYTHON=/path/to/python cargo test --release -p cb-parquet-arrow-format --test interop   # include it
```

To regenerate the pyarrow fixtures: `python3 tests/interop/make_fixtures.py tests/fixtures` (needs `pip install pyarrow`).

## Why columnar

A table of 20,000 log lines has three columns: a timestamp, a level, a message. Stored by row, a query for the timestamps reads every
message too. Stored by column, it reads the timestamp column and nothing else. The same layout compresses better, because a
column's values resemble each other (`INFO`, `WARN`, `ERROR`; timestamps that differ by one), and decodes faster, because a CPU
can run one loop over one type. The demo shows the first effect directly (`SELECT ts` reads 160,800 of 1,097,762 bytes) and the
tests show the second.

## The anatomy of a file

```text
 PAR1                                           4 bytes: the magic number
 ┌ row group 0   (a horizontal slice: here 100 rows; in production tens to hundreds of megabytes)
 │  ┌ column chunk "id"       all of this column's values for these rows, contiguous
 │  │    [dictionary page]     present when the chunk is dictionary encoded
 │  │    data page, data page  a few thousand values each; the unit of encoding
 │  ├ column chunk "name"
 │  └ ...
 ├ row group 1 ...
 FileMetaData                                   Thrift compact: schema, and for every chunk its byte range, size,
                                                encodings, min, max and null count
 footer length                                  u32, little endian
 PAR1
```

Three nested units, each with its own job. The **row group** is the unit of skipping and of parallel work. The **column chunk** is
the unit of projection: a column that is not selected is never fetched. The **page** is the unit of encoding. The footer is at the
*end* because a writer cannot know the byte ranges until it has written them, and because a reader on object storage can fetch the
last few kilobytes with one range request and plan everything else from them.

## Worked example 1: a 162-byte file, byte by byte

One nullable `INT32` column `x` holding `1, NULL, 2`, no dictionary. The bytes (from the demo's writer):

```text
0000  50 41 52 31                    "PAR1"
0004  15 00 15 1c 15 1c              page header: type 0 (data page), uncompressed size 14, compressed size 14
000a  2c 15 06 15 00 15 06 15 06 00  data_page_header: 3 values, encoding PLAIN (0), definition and repetition levels RLE (3); end
0014  00                             end of the page header
0015  02 00 00 00                    definition levels: 2 bytes follow
0019  03 05                          RLE/bit-packed header 0x03 = "one bit-packed group", then 0b00000101: values 1,0,1,0,0,0,0,0
001b  01 00 00 00  02 00 00 00      the two non-null values, PLAIN: 1 and 2. The NULL stores nothing.
0023  15 02 19 2c 48 06 "schema" ... FileMetaData (Thrift compact), 119 bytes: version 1, schema, 3 rows, one row group
0092  77 00 00 00                    footer length: 0x77 = 119
0096  50 41 52 31                    "PAR1"
```

Read the page header like the Thrift rules say. `15` is field-delta 1, type 5 (an `i32`); `00` is the zigzag varint for 0. `1c`
is zigzag 28, which decodes to 14. `2c` is delta 2 (field 5 follows field 3), type 12 (a struct): the `data_page_header`. Inside it,
`15 06` is field 1 = 3 (zigzag 6) values. A zero byte ends each struct. The definition levels say "present, null, present" in
one byte; that is why a NULL costs a single bit in the levels and nothing in the values. `tests/roundtrip.rs` checks the magic, the
footer length arithmetic (`4 + page + footer + 8 = file size`) and these payload bytes.

## Worked example 2: the RLE / bit-packing hybrid

Definition levels and dictionary indices are small integers in long runs. The encoding is runs, each with a varint header; the
low bit chooses the kind.

```text
1,000 times "present" (width 1)   header (1000 << 1) = 2000 = d0 0f      value 01      3 bytes for 1,000 values   (an RLE run)
0 1 2 3 4 5 6 7  (width 3)        header (1 group << 1) | 1 = 03          then 3 bytes    one bit-packed group
                                  bytes 88 c6 fa: value 0 in bits 0-2, value 1 in bits 3-5, value 2 in bits 6-8 ...
```

Bit packing runs from the *least* significant bit of each byte, which is why `0..7` at width 3 is `0b10001000, 0b11000110, 0b11111010`
and not the readable `000 001 010 ...`. `rle.rs` tests this exact output. A run of at least eight equal values becomes an RLE run;
shorter stretches are grouped by eight and padded with zeros, which the reader never reads because it is told how many values to
decode.

## Worked example 3: a dictionary

A `city` column of 5,000 rows holds four distinct strings. Written plain, every row pays four length bytes plus its text. Written
as a dictionary:

```text
 dictionary page   (once per chunk)   Oslo  Lima  Pune  Kyiv           PLAIN, 4 values
 data pages        (per page)         width byte 02, then indices 0 1 2 3 0 1 2 3 ...   RLE/bit-packed: 2 bits per row
```

Two bits per row instead of about eight bytes. And the dictionary buys a second thing: a *query* `WHERE city = 'Rome'` can read the
dictionary page, see that Rome is not in it, and skip the chunk's data pages entirely. `tests/pushdown.rs` shows this on a column
whose min and max are `tag-0` and `tag-7`: statistics cannot exclude `tag-3` (it lies between them), the two-entry dictionary
can, and the reader fetches 620 bytes instead of 3,920 for the column. The writer's `Auto` policy uses a dictionary only when
distinct values are at most half of the non-null values; a column of unique strings would pay the indices for nothing (a test
measures this).

## Worked example 4: what a query reads

Ten row groups of 2,000 rows, three columns. The demo's output, and why each line looks as it does:

```text
SELECT * (everything)                       rows 20000  bytes read 1097762   the whole file minus the footer
SELECT ts                                   rows 20000  bytes read  160800   one column of three, and the cheap one
SELECT message WHERE ts in [6000, 6500)    rows   500  bytes read  108248   statistics skipped 9 of 10 row groups
SELECT ts WHERE level = 'FATAL'             rows     0  bytes read     380   dictionary: FATAL is not among INFO/WARN/ERROR
```

The third line works because `ts` rises with the row number, so each row group's [min, max] are disjoint: a window of 500
timestamps overlaps one row group. If rows were in random order, every row group's range would span the whole domain and
nothing would be skipped (`statistics_cannot_help_when_values_are_scattered` shows this). That is why data lakes sort or
cluster by the columns people filter on, and why Delta, Iceberg and Hudi spend so much effort on file layout.

The fourth line shows the second kind of pruning, and `rows_decoded` and `chunks_read` in `ScanStats` show the third: the
reader decodes the predicate columns first and fetches the other columns only for row groups where a row survives. That is late
materialisation at row-group granularity. Within a chunk, whole-page skipping needs the page index, which this recipe omits.

## Arrow: the other half

Parquet is for storage. What the reader hands a query engine is a `RecordBatch` of Arrow arrays, whose layout is in `arrow.rs`:

```text
Int64 column [5, NULL, 7]      values   [5, 0, 7]        three 8-byte slots; the null's slot holds anything
                               validity [1, 0, 1]        one bit each, packed LSB first: 0b00000101
String column ["ab", NULL, "", "cde"]
                               offsets  [0, 2, 2, 2, 5]  value i is data[offsets[i] .. offsets[i + 1]]
                               data     "abcde"          all bytes back to back
```

No pointers, no per-value allocation, no decoding to read a value. A `sum` can run over the raw `values` slice when there are no
nulls and consult the bitmap only when there are. `slice` returns a view over the same buffers (`Arc`), so handing a batch to
another operator copies nothing: `slicing_shares_buffers` asserts the buffer is the same allocation. This is why Arrow became the
interchange format between DuckDB, Pandas, Polars, Spark and the rest: two systems agree on the layout, so crossing between them costs
a pointer.

## Reading order

| File | What it holds |
|---|---|
| `src/thrift.rs` | The compact protocol: field headers with id deltas, zigzag varints, lists; read into a tree, write from a tree. |
| `src/rle.rs` | The RLE / bit-packing hybrid, with the exact bytes asserted. |
| `src/types.rs` | Types, values (with the byte-wise string order statistics use), `Table`, and `sample_table`. |
| `src/meta.rs` | The footer and page header structures by Thrift field id, with `parquet.thrift` as a comment table. |
| `src/writer.rs` | Row groups, chunks, pages, dictionary choice, statistics. |
| `src/reader.rs` | Footer-first open, the scan plan (statistics, dictionary, late materialisation) and `ScanStats`. |
| `src/arrow.rs` | Bitmaps, primitive and string arrays, zero-copy slices, kernels. |
| `tests/roundtrip.rs` | 60 random tables x 3 dictionary policies x random layouts; the byte-exact tiny file; size effects; damaged files. |
| `tests/pushdown.rs` | Every scan result against a row-by-row filter, and counters that prove the I/O was avoided. |
| `tests/interop.rs` | pyarrow-written fixtures read here; files written here read and checked by pyarrow. |

## Asides

- **Why statistics need an ordering.** "Min" of a byte string means nothing without a stated comparison. Early Parquet files stored
  `min` and `max` with an unspecified order for byte arrays, and writers disagreed (signed or unsigned bytes), so readers could not
  trust them. The format added `min_value`, `max_value` and a per-column `column_orders` list saying "TypeDefinedOrder". This
  writer emits all three. The first version of it did not emit `column_orders`, and pyarrow read the data correctly but reported
  no statistics: the interop test found it.
- **NaN.** `NaN` is unordered, so a min/max that includes one would let a reader wrongly skip a row group. The writer omits the
  statistics for a chunk that contains NaN, as production writers do.
- **Row group size is a trade-off.** Large row groups compress and scan better and make fewer footer entries; small ones give
  finer skipping and fit a parallel worker's memory. Writers default to tens or hundreds of megabytes. The demo uses 2,000 rows only
  so that ten of them fit on a screen.
- **Nulls are not values.** A NULL has no bytes in the values stream; only the definition levels know it exists. That is why a
  column that is 99% NULL is nearly free, and why Parquet's `num_values` counts nulls but the values decoded do not.
- **Where Dremel comes in.** For nested and repeated data, Parquet adds *repetition levels* beside the definition levels, the
  record-shredding scheme from the Dremel paper. This recipe handles flat schemas; `dremel_nested_columnar_shredding` is the
  nested half.

## Real systems, mapped

| This recipe | Elsewhere |
|---|---|
| Footer, then column ranges | S3/GCS readers issue a tail `Range` request, then one request per needed chunk; DuckDB, Trino and Spark all do this |
| Row group statistics skipping | Spark and Trino "filter pushdown", DuckDB's zone-map style skipping, Parquet "bloom filters" for equality on high-cardinality columns |
| Dictionary pruning | Parquet-mr and Arrow C++ readers check dictionaries for `=` and `IN` before reading data pages |
| Page index | The optional column index and offset index let a reader skip pages inside a chunk |
| Files as the unit of a table | Delta Lake, Iceberg and Hudi keep a log or manifest listing Parquet files with their own min/max, so a query prunes *files* before it opens one (see `delta_lake_transaction_log`) |
| Arrow batches | DuckDB and Polars scans produce Arrow-shaped vectors; `pyarrow.Table` is this layout |

## Try it yourself

1. In `writer.rs`, change `dict.len() * 2 <= present.len()` to `true` for `Auto`. Run `dictionary_encoding_shrinks_repetitive_strings_and_not_unique_ones`.
   Which assertion fails and what number does it show?
2. Remove the `(7, ...)` column_orders entry from `encode_footer` and run the interop test with pyarrow available. What does
   pyarrow report? (The data is still correct, `has_min_max` is false.)
3. In the demo, sort the log table by `level` instead of `ts` before writing and rerun the third scan. How many row groups does
   the statistics skip now? Why does `ts` stop helping?
4. Add a `page_rows` of 100 and read one value from the middle of a chunk. How many bytes must you decode? What would a page
   index change? (Offsets and min/max per page let the reader fetch one page.)
5. Make `column_stats` ignore NaN handling and write a column containing `NaN` with a predicate `x > 0`. Which rows go missing?

## Questions you should now be able to answer

- Where is a Parquet file's schema? *In the footer, at the end, so a reader needs one tail read to plan.*
- How does a reader find column `c` in row group `g`? *Footer to row group `g` to column chunk `c`, whose metadata holds its byte
  offset and size.*
- Why can a NULL be free? *Definition levels record presence in a bit; only present values are stored.*
- When does a min/max statistic fail to help? *When the data is not clustered by the column, so every chunk's range covers the domain.*
- What does a dictionary give beyond compression? *A cheap proof that a value is absent, and fast equality on indices.*
- Parquet vs Arrow? *Parquet: compressed, encoded, organised for skipping, for disk. Arrow: uncompressed, flat buffers, for computation.*

## Limits

Flat schemas of five types. Uncompressed only (Snappy, ZSTD and the rest are separate codecs applied to each page's payload; the
footer already records which). Data page v1 only, PLAIN and RLE_DICTIONARY only (no DELTA_*, no byte-stream-split). No page index,
no bloom filters, no INT96, decimals or timestamps (these are annotations over INT32/INT64/FIXED_LEN_BYTE_ARRAY plus a logical type).
The reader holds the whole file in a slice; a real reader fetches ranges. A nested schema is rejected with a clear error.
