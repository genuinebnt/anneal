# cb-timeseries-tag-index

A monitoring system stores millions of *series*, each a stream of (time, value) samples named by a set of labels:
`http_requests_total{job="api", env="prod", status="500", instance="host-4242"}`. Almost every question asks for series by label: "the
error rate of every prod api instance", "everything except status 200", "all instances whose name starts with `host-12`". Finding those
series is a separate problem from storing their samples, and it is the one that fails first. A database can hold a trillion samples
and still fall over because it has too many *series*.

The answer is an **inverted index**, the same structure a search engine uses. For each label pair (`job="api"`) keep the sorted list of
ids of the series that have it, called a **postings list**. A query becomes set algebra on those lists: `job="api" AND env="prod"` is
an intersection, `job=~"api|db"` is a union, `status!="200"` is a difference. No series is touched until the lists are combined. This
crate builds that index, the compressed form it is stored in, the query semantics that trip people up, and a head-and-segments
database around it, then measures what makes it cost memory: cardinality and churn.

Samples are out of scope here. See the Gorilla and TSM recipes in this cookbook for how the values are stored.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-timeseries-tag-index    # seven experiments, ending in "all assertions passed"
cargo test --release -p cb-timeseries-tag-index   # 28 tests
```

## Reading order

| File | What it holds |
|---|---|
| `src/labels.rs` | `Labels`: a sorted label set; its canonical string is the series identity. |
| `src/postings.rs` | Sorted-list algebra with galloping; `Compressed` delta-varint postings with skip pointers and a seekable `Cursor`. |
| `src/matcher.rs` | `Matcher` (`=`, `!=`, `=~`, `!~`) and a small anchored regex. |
| `src/index.rs` | `Index` (name -> value -> postings), `select_from` (the query algorithm), `scan` (the oracle). |
| `src/db.rs` | `Segment` (frozen, compressed), `Db` (head plus segments, time pruning, retention). |
| `tests/tags.rs` | 28 tests, including `select` against a plain scan for 3000 random matcher sets. |

## Part 1: series, labels and ids

A series is identified by its **label set**: the same labels in any order are the same series, and a label with an empty value is the
same as no label (a convention Prometheus follows, which matters in Part 3). `Labels` sorts its pairs and prints them in one canonical
string, which is the key of a hash map from labels to a small integer, the **series id**.

Ids are handed out in the order series first appear: 0, 1, 2, ... This is deliberate. When a new series arrives, its id is larger than
every id in every list, so adding it to the lists for its labels is an *append*, and the lists stay sorted without any searching or
shifting. Writing to the index costs a hash lookup for the known series and a few appends for a new one. Because the lists are sorted
integers, everything downstream (intersection, union, compression) is cheap.

Here is a six-series index (experiment 1):

```
series 0: {env="prod",job="api",status="200"}
series 1: {env="prod",job="api",status="500"}
series 2: {env="dev",job="api",status="200"}
series 3: {env="prod",job="db"}
series 4: {env="dev",job="db",status="500"}
series 5: {env="prod"}

postings: job=api [0,1,2]  job=db [3,4]  env=prod [0,1,3,5]  env=dev [2,4]  status=200 [0,2]  status=500 [1,4]
```

## Part 2: set algebra, and why galloping

`job="api", env="prod"` is the intersection of `[0,1,2]` and `[0,1,3,5]`, which is `[0,1]`.

The textbook merge walks both lists in step: cost `|a| + |b|`. That is wasteful when the lists differ a lot in size, which is the
common case (`instance="host-4242"` has one entry, `job="api"` has twenty-five thousand). The fix is to walk the *short* list and, for each
of its ids, find that id in the long list by **galloping**: step forward 1, 2, 4, 8, ... until you pass it, then binary-search the last
gap. Cost is `|short| * log(|long| / |short|)`. Experiment 3 intersects short lists with a two-million-id list:

```
short list       linear merge      galloping
10                    1908 us           1 us
1000                  2064 us          56 us
100000                2131 us        1552 us
```

With 10 ids it is thousands of times faster. With 100,000 ids against two million the gap nearly closes (the two lists are within a
factor of 20 of each other), which is why `intersect` switches to the plain merge when the sizes are within 16x.

With more than two lists, `intersect_many` starts from the **shortest**. The running result can only shrink, so every later step is
bounded by the smallest list, and a rare label value makes the whole query cheap whatever else is in it.

## Part 3: the matcher rules that surprise people

A **matcher** is a label name, an operator and a value: `=`, `!=`, `=~` (regex), `!~` (not regex). A regex is anchored at both ends,
so `api` does not match `api2`.

The rule that decides everything: **a series without a label reads as having that label equal to the empty string.** So:

* `status!="500"` is true for a series with `status="200"` *and* for a series with no `status` label at all.
* `status=""` selects the series that lack the label. `status!=""` selects the series that have it.
* `status=~".*"` accepts every series, including those without the label, because `.*` accepts the empty string.

This causes a problem for the index: a series without `status` appears in *no* postings list for `status`, so you cannot find the series
`status!="500"` selects by looking up lists. The solution is in `select_from`, and works like this. Split the matchers in two:

* A matcher that **rejects the empty string** (`job="api"`, `job=~"a.*"`, `status!=""`) can be answered from lists. Take the union of the
  postings of every value of that label the matcher *accepts*. These unions are intersected.
* A matcher that **accepts the empty string** (`status!="500"`, `status=""`, `env!~"dev"`) is answered by its *complement*. Take the
  union of the postings of every value it *rejects*, and subtract that from the result. If there are no positive matchers, start from all
  series.

Worked through on the six series above (experiment 1):

```
job="api", env="prod"               -> [0, 1]
job="api", status!="500"            -> [0, 2]       positive: job=api [0,1,2]; subtract status=500 [1,4]
env="prod", status!="500"           -> [0, 3, 5]    positive: env=prod [0,1,3,5]; subtract [1,4]: 3 and 5 have no status, so they stay
env="prod", status!=""              -> [0, 1]       status!="" rejects "", so it is positive: union of all status lists [0,1,2,4]
env="prod", status=""               -> [3, 5]       the complement of "has any status": [0,1,3,5] minus [0,1,2,4]
job=~"api|db", env!~"dev"           -> [0, 1, 3]    positive: [0..4]; subtract env=dev [2,4]
```

The third line is the one people get wrong: if you implemented `!=` as "has a different value" you would return `[0]` and silently drop
series 3 and 5. The test `negative_matchers_alone_start_from_every_series` pins these cases, and `select_equals_a_scan_for_random_matchers`
runs 3000 random matcher sets (equal, not equal, regex, negated regex, missing labels, empty values) against `scan`, which tests each
matcher on every series' label string, and compares.

The small regex supports literals, `.`, `*`, `+`, `?`, `|` and escapes, and rejects groups and classes with an error. It is a stand-in
for a real engine (Prometheus uses Go's RE2), and the algorithm around it does not depend on it.

**Regexes cost by the number of values, not series.** A regex has no list to look up, so `select_from` tests it on *every value* of the
label and unions the postings of the values that match. For `job` with 8 values this is nothing. For `instance`, a label with one value per
series, it is a scan of 200,000 strings:

```
  job="api" (8 values)                                25057 series        18 us
  job=~"a.*" (scans 8 values)                         50056 series       760 us
  instance="host-77"                                      1 series         3 us
  instance=~"host-77.*" (scans 200000 values)          1111 series     23934 us
```

(The 760 us for `job=~"a.*"` is mostly sorting 50,000 ids; `union_many` concatenates and sorts once, because folding pairwise copies the
growing result once per list and is quadratic when a regex matches thousands of values.) A regex that is a plain literal prefix could be
answered by a range scan in a sorted value map; this recipe does not.

## Part 4: index against scan

Experiment 2 builds 200,000 series with five labels (`__name__`, `job`, `env`, `status`, one unique `instance`) in about 400 ms, giving 1 million
postings entries, and answers six queries both ways:

```
query                                            series   index us    scan us
instance="host-4242"                                  1          1      28531
job="api", env="prod", status="500"                1734        590      26233
job="api", status!="200"                          20013        320      25799
job=~"api|db", status=~"5.."                      20146       2820      37328
instance=~"host-1234.*"                             111      19599      45194
status!="200"                                    160153        816      30218
```

(Timings are from one run on a shared machine and move around. The ratios hold.) A scan costs about the same whatever the query, since it tests
every series. The index costs about the size of the lists it combines: a single instance takes a microsecond, a query that returns 160,000
series takes under a millisecond. The one query where the index is only twice as fast is the regex over the unique `instance` label, for the
reason above.

## Part 5: compression

Postings are sorted integers, so store the *gaps*. Dense lists have small gaps, and small gaps fit in one byte as a **varint** (7 bits per
byte, high bit set meaning "more follows"). `Compressed` keeps blocks of 128 ids: the first id of a block as an absolute varint, the other 127
as gaps. Every block after the first has an entry in a **skip table**: its first id and its byte offset. A `Cursor` can then `seek(target)` by
binary-searching the table, jumping to the right block, and decoding at most 128 ids. The first block starts at offset 0 and needs no entry,
so a list of one block (the common case for a rare value) pays nothing for the table.

```
  dense (job=api: every id)        100000 ids  raw   400000 B  compressed   107683 B
  sparse (gaps of 997)             100000 ids  raw   400000 B  compressed   207793 B
  singleton (unique instance)           1 ids  raw        4 B  compressed        3 B
  the whole 200k-series index: raw 3906 KB, compressed 1411 KB
```

Dense lists approach one byte per id and sparse ones two, because a gap of 997 needs two varint bytes. The whole 200,000-series index drops
to about 36% of its raw size, though more than a third of that is lists of length one that cannot shrink. An earlier version of this crate charged
every list a skip entry; a realistic index then came out *larger* than raw, because 200,000 singleton lists each paid 12 bytes of table to
save nothing. That is why the first block is implicit.

Compressed lists are also *queried* compressed: when every matcher is a plain `=`, `Segment::select` intersects the cursors directly, the
shortest list driving and the others seeking, and decodes only what it touches. A test checks the cost: seeking to the middle of a
100,000-id list decodes at most one block, and seeking to a block's first id decodes one id.

## Part 6: head, segments, time and retention

`Db` has the structure of a Prometheus-style TSDB.

* The **head** is a mutable `Index` that takes writes.
* `cut()` **freezes** the head into a `Segment`: the same series table and bounds, with postings compressed. The head starts empty.
* A series that is still active after a cut is a *new* series in the new head, with a new id. Ids belong to one index. Series with the
  same labels in several segments are the same series to the user, so `select` deduplicates by label set.
* Each segment records the earliest and latest timestamp of any sample in it, and each series in it its own bounds. A query has a time
  range. A segment whose span does not overlap is **never opened** (a counter checks it), and in an opened segment a series whose bounds
  miss the range is dropped.
* **Retention** drops whole segments whose newest sample is older than a cutoff: deleting the entire index at once, with no per-series work.

Experiment 6 makes the cost of cutting visible. Pods are replaced every hour (100 alive at a time, 24 hours):

```
  100 pods alive at any time, replaced every hour for 24 hours
  series alive in the last hour: 100; series ever seen in the day: 2400; series entries across segments: 2400
  retention at hour 20 drops 20 of 24 segments; a query for the last hour opens one segment either way
```

## Part 7: cardinality, the real limit

The index size is the number of series and the number of postings entries (one per series per label). Samples do not enter into it. A series
is created by every new *combination* of label values, so a label multiplies the series count by the number of its values that occur
with the existing combinations (experiment 5):

```
labels                                                 series  label pairs list entries
job (5) x env (3) x instance (40)                         600           48         1800
... x status (5)                                         3000           53        12000
... x user_id (50 ids per instance, none shared)        30000        30048       120000
```

* Adding `status` with 5 values multiplied the series by 5, and the lists by 6.7.
* Adding `user_id` multiplied the series by 50 *and* made 30,000 label pairs, one per series, so the postings are 30,000 lists of length
  4 with nothing to share. This is **high cardinality**: a label whose values are (nearly) unique per series. It gives the index no
  selectivity it did not already have (the series id *is* the id), costs a list per series, and makes regexes on that label scan every
  series.

The rules that follow: put things you want to *filter or group by* in labels (job, env, status), and keep things that identify one event (request
id, user id, session) out of them, in the sample's value or a log. And bound every label's values.

**Churn** is the same problem along time. A deployment that replaces its pods hourly creates 100 new series every hour even though 100 are
alive at any moment. After a day the index has 2,400 series for a system that has never had more than 100 running. The head grows, and
each segment contains the entire churned population of its window. Cutting the head frequently and dropping segments by time are the defences.

## Asides

**A search engine's index is the same thing.** Replace series with documents, label pairs with terms, `AND` with intersection, `NOT` with
difference. Lucene's postings use the same delta encoding, block skipping, and shortest-list-first strategy. The difference is that a time
series index is almost all *exact-match* terms, so regexes are the rare, expensive path.

**Why ids are 32-bit.** 4 billion series per index is more than a single head or block will hold, and 4 bytes per entry is the cost you
pay. Segments restart ids from zero, so the limit applies per segment.

**Roaring bitmaps are the alternative.** Dense lists (a label every series has) are cheaper as bitmaps, and a hybrid (arrays for sparse
chunks, bitmaps for dense ones) is what Roaring does. This recipe uses delta-varint because the lists are mostly sparse or small. Dense
lists are the case where bitmaps win.

**`__name__` is a label.** The metric name is an ordinary label, so `http_requests_total{...}` is the matcher `__name__="http_requests_total"`
and has a postings list like any other.

**What the index does not store.** There are no values here. A real engine gets from series id to samples with a table of chunk references
per series, which is why the index and the chunks are tied together by the id.

## Real systems, mapped

Everything in this table is from memory and **UNVERIFIED** against the sources, since the container reads only this repository.

| This recipe | In real systems |
|---|---|
| `Index`: name -> value -> postings, ids by first appearance | Prometheus TSDB head: `MemPostings` (a map of label to value to sorted series refs, appended in order). |
| `Segment`: frozen, compressed | A Prometheus TSDB *block*: an index file with a postings table, series table, and label index; also InfluxDB's TSI log files and index files, VictoriaMetrics' `indexdb`. |
| `select_from`, complement for empty-matching matchers | Prometheus' `PostingsForMatchers`, which does the same positive/subtract split. |
| `Compressed`: delta-varint with skip table | Prometheus blocks store postings as plain 4-byte refs; Lucene, InfluxDB's TSI (roaring bitmaps) and VictoriaMetrics (compressed mergesets) compress. UNVERIFIED how each does it. |
| `Db::cut`, `drop_before` | Head compaction to a block every two hours, and block retention. |
| Cardinality and churn | Prometheus' "cardinality is the limit" guidance; `sample_limit` and series limits; InfluxDB's high-cardinality work (the article linked in `lib.rs`). |
| Not here | A write-ahead log for the head, series deletion, `label_values` with matchers, a real regex engine and prefix optimisation, bitmap postings, memory-mapped index files, the chunk table, replication. |

## Break it yourself

Each row is one edit to `src/`, then `cargo test --release --no-fail-fast`. Every edit was run and reverted (the files were diffed against a saved copy
afterwards). Four rows were caught only by tests added afterwards, because they change cost and not answers; those rows say so.

| Edit | Tests that fail |
|---|---|
| `gallop` starts the binary search one element too far | 6: `gallop_finds_...`, `set_operations_match_btreeset`, `select_equals_a_scan...`, and three more |
| `union` drops elements found in both lists | `set_operations_match_btreeset` |
| The varint continuation bit is not set | 5: every roundtrip and seek test |
| The cursor skips the last block | 3: roundtrip, segment equals head, compressed intersection |
| A negative matcher is not subtracted | `negative_matchers_alone_start_from_every_series`, `select_equals_a_scan...` |
| `!=` looks up no list | the same two |
| No matchers returns nothing instead of all series | the same two |
| Labels are not sorted when a series is built (order changes identity) | 3 |
| A new series reuses the last id | 4 |
| The regex is not anchored at the end | `regex_is_anchored_and_supports_the_basics` |
| Bounds are not updated for a series written again | `the_same_labels_in_any_order_are_one_series` |
| Retention keeps the wrong side | `retention_drops_whole_segments` |
| Seek ignores the skip table | `seek_decodes_about_one_block_not_the_whole_prefix` and `compressed_intersection_is_driven_by_the_shortest_list` (added after this survived) |
| The skip table is searched with `<` instead of `<=` | `seek_decodes_about_one_block_not_the_whole_prefix` (added after this survived) |
| A segment outside the time range is opened anyway | `segments_outside_the_range_are_never_opened` (added after this survived) |
| Series time bounds are ignored in the head | `head_queries_respect_series_time_bounds` (added after this survived) |
| **Not caught:** the galloping threshold is changed so galloping always runs | none. It changes the cost, not the answer; only the timing in experiment 3 shows it. |
| **Not caught:** `difference` does not advance its position after a match | none. The next element of `a` is larger, so the search moves on regardless: an equivalent mutant. |
| **Not caught:** `intersect_compressed` drives from the longest list instead of the shortest | none. Same answers, more work. The cost test drives cursors by hand and does not go through this function. |

## Questions you should now be able to answer

1. Why can the head index append a new series to a postings list without searching?
2. `status!="500"` on a series with no `status` label: does it match, and how does the index find it, given that it appears in no `status` list?
3. Why does `intersect_many` start with the shortest list? What does galloping change when the lists differ in size by a factor of a million?
4. A regex matcher on a label with a million distinct values: what does it cost, and what about on a label with ten?
5. What does a skip table do for a `seek`, and why does a list of fewer than 128 ids not need one?
6. Why do dense postings compress to about one byte per id and sparse ones to two?
7. An engineer adds `request_id` as a label. What happens to the index, and what should they do instead?
8. Why does a cluster that never runs more than 100 pods at once still end up with thousands of series, and which two mechanisms in `Db` limit the damage?

## What this does not do

* **No samples.** Only series identity and time bounds; the chunk table that maps a series id to its data is missing.
* **No write-ahead log, no durability, no deletion of single series.** The head is memory, and segments are in memory too.
* **A toy regex.** Literals, `.`, `*`, `+`, `?`, `|` only; no groups, classes or counted repeats; backtracking with no memo, so nested repeats
  on a long input can take a long time. No prefix optimisation.
* **No bitmap postings.** Dense lists are delta-varint compressed only.
* **No `label_values` filtered by matchers, no series-count limits,** and no tracking of per-label cardinality, which a real system exposes.
* **Timings are from one run** on a shared machine; the counts (series, entries, bytes) are exact.
