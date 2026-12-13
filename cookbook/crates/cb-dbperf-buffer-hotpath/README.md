# cb-dbperf-buffer-hotpath

The buffer pool hit path under threads, eviction in batches and scan resistance. Crate 3 of the
[database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `pools` | four hit paths over the same frames: global mutex + map; 64 partitions of `RwLock<HashMap>` with atomic pins; a state word per page id pinned by CAS; an optimistic version word where readers write nothing |
| `evict` | a clock pool over a model disk that counts calls; eviction of 1 to 64 victims at once, dirty victims written as sorted runs |
| `scan` | hit rate of a hot set while a scan streams through, with and without a private scan ring |
| `usl` | least-squares fit of the universal scalability law and its peak |

## Run it

```sh
cargo run --release -p cb-dbperf-buffer-hotpath     # about 60 seconds
cargo test --release -p cb-dbperf-buffer-hotpath    # 7 checks, about 1 second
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

## What one run showed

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

## Not done

Real page misses and eviction under threads (the eviction model is single-threaded), a lock-free eviction queue, the swizzled-pointer
design of LeanStore (see `cb-buffer-management-vmcache-swizzling`), huge pages for frames (the VM allows 2 MiB only), 16 KiB pages
and 128-byte lines on the M4, and a fit on a machine with more than 4 cores. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
