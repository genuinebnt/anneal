# cb-dbperf-buffer-hotpath

The buffer pool hit path under threads, eviction in batches and scan resistance. Crate 3 of the
[database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `pools` | four hit paths over the same frames: global mutex + map; 64 partitions of `RwLock<HashMap>` with atomic pins; a state word per page id pinned by CAS; an optimistic version word where readers write nothing. Pages are 4 KiB or any other size; a fix can read the header or the whole page |
| `atomics` | the price of one atomic add (`fetch_add`, a compare-exchange loop, `ldxr`/`stxr` written out, and a plain load and store), on one shared line or one line per thread |
| `evict` | a clock pool over a model disk that counts calls; eviction of 1 to 64 victims at once, dirty victims written as sorted runs |
| `scan` | hit rate of a hot set while a scan streams through, with and without a private scan ring |
| `usl` | least-squares fit of the universal scalability law and its peak |

## Run it

```sh
cargo run --release -p cb-dbperf-buffer-hotpath     # about 2 minutes
cargo test --release -p cb-dbperf-buffer-hotpath    # 9 checks, about 1 second
```

## Checks

- Writer threads rewrite page headers (eight words that must stay equal) while readers read: no path ever returns a torn page. Removing
  the version check from the optimistic path makes that test fail (tried).
- Pages the writer does not touch always read their initial value.
- Eviction: 30,000 random reads and writes against a model, for batch sizes 1, 2, 3, 8, 40 and 1000, three seeds each; every read
  returns the latest write and the disk is correct after a flush.
- Batching cuts write calls and eviction rounds (asserted with a wide margin); the scan ring keeps the hot set at 100 percent while the
  plain clock falls below 90 (asserted).
- The scalability fit recovers known parameters exactly from a synthetic curve.
- A whole-page scan returns the sum of every word, on every path and both page sizes; atomic adds lose nothing (the plain load and store may).

The optimistic writer makes the version odd with `compare_exchange(Acquire)` and then needs `fence(Release)` before it writes the page. The
fence was missing until the M4 work: `Acquire` orders what follows after the load of the exchange, not after its store of the odd value, so on
Arm the new words may become visible first and a reader may accept them under the old version. x86-64 keeps the order anyway. A stress run of
the old code on the M4 (3 runs of 10 s, 3 readers) saw no torn read, and neither did the litmus run of the same omission in
`cb-dbperf-latches-timestamps`: the bug is from the memory model, not from an observed failure.

## What one run showed

The x86 tables first; the Apple M4 Pro run follows them.

4 vCPU x86-64 VM; the 8-thread column is oversubscribed. Million reads per second, all threads together, 1 million reads a thread.

| Path | 1 thr | 2 | 4 | 8 | Skewed (80% on 8 pages), 1 / 2 / 4 thr |
|---|---|---|---|---|---|
| global mutex + map | 17.1 | 3.4 | 1.8 | 1.9 | 24.3 / 3.3 / 2.4 |
| partitioned map, atomic pin | 21.8 | 19.7 | 29.1 | 29.2 | 23.8 / 5.7 / 5.2 |
| pin word per page (CAS) | 60.3 | 82.7 | 144.7 | 123.7 | 58.7 / 16.1 / 15.2 |
| optimistic version | 76.8 | 145.7 | 296.8 | 248.7 | 85.5 / 134.5 / 276.0 |

- The global mutex gets slower with every thread (17 to 1.8 Mops at 4 threads): a convoy on one lock.
- Partitioning fixes the uniform case (29 Mops at 4 threads) and does nothing for skew, where 80 percent of reads still meet the same
  few partitions and the same pin counters: 5.2 Mops.
- The pin word has no table and no lock and is 5x faster at one thread, but on skewed reads it collapses (15 Mops at 4 threads):
  every reader writes the same cache line, so the line moves between cores.
- Optimistic reads write nothing, so hot pages cost the same as cold ones: 276 Mops at 4 threads on the skewed workload, 115 times the
  global mutex. This is why LeanStore, vmcache and Umbra use version-validated reads on the hit path.
- Batched eviction (pool of 256 frames, a moving sequential write front plus 10 percent random writes, 100,000 writes): write calls
  fell from 99,718 at batch 1 to 11,785 at batch 64, and eviction rounds from 99,718 to 1,559. Hit rate was 0 percent in all cases:
  this workload never rereads, so it shows the write side only. A real pool trades this against hit rate (a large batch evicts pages
  that would have been hit); that trade was not measured.
- Scan ring: with a 200-frame pool, a 150-page hot set and 20,000 scan pages, the plain clock kept 0.0 percent of hot reads as hits
  after the scan arrived; a 32-frame ring kept 100 percent. This is a simulation and a worst case (the scan outruns the clock hand), so the
  size of the effect is model-dependent; the direction is the point.
- **The scalability fit** returns sigma above 1 for the collapsing curves (13.0 for the global mutex). The law has no term for a curve
  that falls from the first added thread, so for those rows the numbers only say "retrograde". The fit is meaningful for the optimistic
  and uniform rows. Four points, one of them oversubscribed, is too few to trust the second digit.

## On the MacBook Pro (Apple M4 Pro)

Apple M4 Pro (8 performance and 4 efficiency cores), 24 GB, macOS 27.0, rustc 1.98.1, 128-byte lines, 16 KiB pages. Median of 3 runs;
the machine was not quiet (another process held one core at 100%), so the 12-thread column shares a core with it. There are no huge
pages to measure: macOS on Apple silicon has no `MAP_HUGETLB`.

| Million fixes a second, uniform | 1 thr | 2 | 4 | 8 | 10 | 12 |
|---|---|---|---|---|---|---|
| global mutex + map | 50 | 24 | 8.7 | 6.2 | 9.1 | 8.8 |
| partitioned map, atomic pin | 52 | 49 | 39 | 38 | 40 | 41 |
| pin word per page (CAS) | 175 | 151 | 119 | 131 | 132 | 137 |
| optimistic version | 207 | 406 | 728 | 866 | 1,021 | 1,127 |

| ns per fix, as one thread sees it | 1 thr | 4 | 8 | 10 |
|---|---|---|---|---|
| partitioned map, uniform / skewed | 19 / 16 | 102 / 470 | 209 / 1,181 | 252 / 1,702 |
| pin word, uniform / skewed | 5.7 / 4.5 | 34 / 149 | 61 / 661 | 76 / 1,068 |
| optimistic, uniform / skewed | 4.8 / 4.1 | 5.5 / 4.3 | 9.2 / 7.4 | 9.8 / 7.7 |

| 64 MiB of frames | 4 KiB: fix, 1 / 8 thr (M/s) | 16 KiB: fix, 1 / 8 thr | 4 KiB: scan, 1 / 8 thr (GB/s) | 16 KiB: scan, 1 / 8 thr |
|---|---|---|---|---|
| partitioned map | 35 / 44 | 39 / 44 | 12 / 66 | 22 / 131 |
| pin word | 84 / 135 | 95 / 103 | 13 / 87 | 24 / 138 |
| optimistic | 89 / 547 | 113 / 503 | 14 / 86 | 24 / 135 |

| One atomic add, ns | 1 thr | 2 | 4 | 8 | 12 |
|---|---|---|---|---|---|
| one counter: `fetch_add` (`ldadd`) | 1.8 | 8.4 | 36 | 214 | 501 |
| one counter: compare-exchange loop | 1.8 | 4.8 | 58 | 318 | 1,336 |
| one counter: `ldxr`/`stxr` loop | 2.3 | 8.7 | 38 | 121 | 253 |
| a line each: `fetch_add` | 1.8 | 1.8 | 1.8 | 2.3 | 3.6 |

- Every atomic path is 2 to 3 times faster alone than on the VM, and only the optimistic one still gains from threads: 1.1 billion fixes a second on
  12 threads. A pin costs two atomic writes to a line; once 8 threads want the same line each add takes a fifth to half a microsecond, which is the
  whole cost of the skewed pin paths.
- **Honest surprise:** under heavy contention the `ldxr`/`stxr` loop was twice as fast as the single `ldadd` instruction (253 against 501 ns at 12
  threads), though 30% slower alone. These are totals divided by operations, so a loop that lets one core keep the line for several adds looks
  faster; fairness was not measured, and neither was the cause.
- Frames of 16 KiB scan 1.6 to 1.8 times faster than 4 KiB ones per core. Fixes on the header change little: 4 KiB against 16 KiB is not what the
  hit path pays for.
- The scalability fit on six points: optimistic `sigma` 0.085, `kappa` 0.0027; the mutex and the partitioned paths are retrograde again (`sigma` above 1).

## Not done

Real page misses and eviction under threads (the eviction model is single-threaded), a lock-free eviction queue, the swizzled-pointer
design of LeanStore (see `cb-buffer-management-vmcache-swizzling`), huge pages for frames (the VM allows 2 MiB only; the Mac
has none), and padding the state words to their own lines, which the skewed pin-word numbers ask for. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
