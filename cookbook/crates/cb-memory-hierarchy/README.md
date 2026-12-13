# cb-memory-hierarchy

The memory system measured from the outside, one layer at a time: the caches (found from the shape of a latency curve, with
no counters), the cost of a stride, the first touch of a page, the translation cache (TLB) and huge pages, `read` against
`mmap`, the instruction cache, false sharing and the effect of sorted data on a branch. Each experiment changes one variable
and holds the arithmetic fixed.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-memory-hierarchy     # eight tables, about 1.5 minutes; the ladder runs to 1 GiB
cargo test --release -p cb-memory-hierarchy    # 22 checks, about 10 seconds
```

The ladder needs 1 GiB of free memory and the file test writes 256 MiB to the temporary directory.

## What the run shows

One x86-64 cloud VM with a recent Intel Xeon: 48 KiB of L1 data and 2 MiB of L2 per core, 4 cores, 4 KiB pages, transparent
huge pages on request. Nothing was run on a Mac or on Windows.

| Experiment | Result |
|---|---|
| Pointer chase, 8 to 48 KiB | 1.5 ns per step, the L1 hit time |
| 64 KiB to 1.5 MiB | 4.9 ns, the L2 hit time |
| 2 MiB and up | 17 ns, then 32 to 36 ns at 3 to 6 MiB, rising to 90 to 170 ns by 12 to 64 MiB |
| 128 MiB to 1 GiB | 175 to 245 ns, main memory |
| Stride 1 against stride 16 (a new line per read) | 0.39 ns against 5.0 ns |
| First touch of a page | 1.1 to 1.2 microseconds, one fault per page |
| Second touch | 13 to 23 ns |
| Page-sized chase, 4 KiB pages, 4 to 64 MiB | 7 to 16 ns |
| Same, with huge pages | 5.6 ns, flat |
| Same at 1 GiB | 159 ns against 89 ns with huge pages |
| 256 MiB file summed with `read` | 74 ms |
| Same by `mmap`, faulting on touch | 176 ms; 163 ms with populate |
| 1 against 1,024 distinct 529-byte functions in a loop | 8.5 ns against 19.4 ns per call |
| 4 threads, counters on one line | 182 ns per increment, against 5 ns with one line each |
| Sum of bytes at least 128, random against sorted | 3.1 against 0.31 ns per element |

## Mistakes the first versions made

Each is kept in a doc comment, because each is the kind of mistake the lab exists to teach.

- The page-sized chase put every node at the same line offset, so the nodes fought for a few cache sets. It reported 80 ns
  at 4,096 pages with small pages and with huge pages alike, the same wrong answer from both. Spreading the offsets fixed it.
- A stride table that went to 4,096 elements showed a speed-up, because the wrapped index shrank the footprint into the cache.
- A false-sharing test with plain loads and stores showed no slowdown on this VM, and the cause is unknown. `fetch_add`, which
  a shared counter uses in real code, shows it.

## What was not run

No hardware counters (so no cache-miss counts), no NUMA, no Apple silicon, no Windows. On the M4 the line is 128 bytes and
pages are 16 KiB, so every size in the ladder moves. The plan lists those runs.
