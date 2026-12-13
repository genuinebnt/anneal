# cb-dbperf-memory-contexts

Allocation as a cost centre. Crate 13 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `arena` | a chunked bump arena; handles (chunk, offset, length) instead of references, so it is safe code and chunks never move; `reset` keeps the first chunk for the next query |
| `layouts` | the same byte strings held three ways: one `Box<[u8]>` each, in the arena, packed into one buffer with end offsets |
| `padded` | strings with 16 spare bytes after the last, copied in 16-byte steps that ignore where each string ends, against an exact copy |
| `result` | result rows to a wire format: clone into owned rows then serialize, against serialize straight from borrowed rows into a reused buffer; a parser for the oracle |

Checks (`tests/oracle.rs`, 6, the sixth: over-copying appends exactly what an exact copy appends, at every length around the step), with the counting allocator from `cb-perf-measure` installed so allocation counts are exact and asserted: arena handles stay valid across growth and an oversize request;
`reset` leaves a chunk that serves the next small query with **zero** allocations; the three layouts return identical strings for 0, 1, 5 and 3,000 items;
a box per string allocates once per non-empty string while the arena needs at most 6 allocations and the packed layout at most 3 for 20,000 strings; both result paths write identical bytes, the borrowed path
allocates nothing into a presized buffer, and the cloning path allocates per row.

## Run it

```sh
cargo run --release -p cb-dbperf-memory-contexts     # about 15 seconds
cargo test --release -p cb-dbperf-memory-contexts    # 6 checks
```

## What one run showed

The x86 tables first; the Apple M4 Pro run follows them. The "system" allocator is not the same one on the two machines: glibc on the
VM, macOS's libmalloc on the Mac.

4 vCPU x86-64 VM with glibc malloc. The counting allocator adds one thread-local add per allocation (about 1 to 2 ns). Allocation counts are exact and repeat; timings moved 10 to 40 percent between runs.

| 2 M strings, 8 to 64 B, ns per string | build | scan | drop | allocations | MiB requested |
|---|---|---|---|---|---|
| a box each | 46.8 | 4.3 | 10.1 | 2,000,001 | 99.2 |
| arena, 1 MiB chunks | 44.9 | 3.7 | 0.0 | 76 | 91.9 |
| packed with offsets | 23.2 | 3.0 | 0.8 | 2 | 76.3 |

| Zeroed scratch per batch, every page touched, us | 64 KiB | 1 MiB | 16 MiB | 64 MiB |
|---|---|---|---|---|
| fresh (`vec![0; n]`) | 1.2 | 17.8 | 790 | 16,782 |
| reused (`fill(0)`) | 1.2 | 17.6 | 730 | 6,471 |

| 4 M boxes of 64 B, ns per box | same thread frees | another thread frees |
|---|---|---|
| | 11.5 | 192.3 |

| 1 M result rows | ns per row | allocations |
|---|---|---|
| clone, then serialize | 108.1 | 1,000,024 |
| serialize borrowed into a reused buffer | 10.6 | 0 |

| Workbench query (200 k orders) | allocations | MiB requested |
|---|---|---|
| v0 rows and std maps | 36 | 3.3 |
| v1 columns | 7 | 0.9 |
| v2 flat join | 7 | 1.1 |
| v3 fused loop | 4 | 0.5 |

- Allocation count and time moved together at the extremes: a box each made 2 million allocations and cost 10 ns a string to free, the packed layout made 2 and cost 0.8 ns. Packed build was twice as fast (23 against 47 ns).
- **Honest negative:** the arena did not speed up the build (45 against 47 ns for a box each). It paid at the other end: 76 allocations instead of 2 million and no per-object free (0.0 against 10.1 ns). Its build path does more work per string than the packed layout (a chunk check, a 12-byte handle pushed to a list that is not pre-sized), and glibc's small-allocation fast path is already cheap. The cost of that extra work was not isolated.
- A fresh zeroed buffer cost the same as clearing a reused one up to 1 MiB, because malloc hands the same freed memory back. At 64 MiB the fresh buffer was 2.6 times slower (16.8 against 6.5 ms) most likely because the allocator returns it to the kernel and the next one faults in every page again (a page-fault count would confirm it; none was taken). Large per-batch scratch should be kept and reused.
- Freeing a box on a different thread than the one that allocated it cost 192 ns against 11.5 ns, 17 times more. That figure includes a channel hand-off, so not all of it is the free. A producer-consumer pipeline that drops what its upstream allocated is where this shows.
- Serializing from borrowed rows into a reused buffer was 10 times faster than cloning rows first (10.6 against 108 ns) and made no allocation. Returning owned rows from an API costs a clone per row that the wire format never needed.
- The four workbench query versions made 36, 7, 7 and 4 allocations. The 30 or so allocations in the first version are bucket and map growth. They are few, so allocation count is not what separates these versions: their time differences come from layout and access, as the workbench crate shows.

## On the MacBook Pro (Apple M4 Pro)

Apple M4 Pro (8 performance and 4 efficiency cores), 24 GB, macOS 27.0, rustc 1.98.1. Median of 3 runs; the machine was not quiet
(another process held one core at 100%). The allocator is macOS's own (libmalloc), and pages are 16 KiB.

| 2 M strings, 8 to 64 B, ns per string | build | scan | drop | allocations |
|---|---|---|---|---|
| a box each | 19.6 | 1.5 | 12.7 | 2,000,001 |
| arena, 1 MiB chunks | 13.1 | 1.6 | 0.0 | 76 |
| packed with offsets | 12.4 | 1.4 | 0.0 | 2 |

| Copy 2 M strings into one buffer, ns per string | exact | 16-byte steps over padding |
|---|---|---|
| lengths 1 to 15 | 9.1 | 0.78 |
| lengths 8 to 64 | 11.3 | 4.8 |
| all 8 | 2.5 | 0.82 |

| Zeroed scratch per batch, us | 64 KiB | 1 MiB | 16 MiB | 64 MiB |
|---|---|---|---|---|
| fresh (`vec![0; n]`) | 0.5 | 5.6 | 141 | 571 |
| reused (`fill(0)`) | 0.3 | 4.8 | 80 | 341 |

| 4 M boxes of 64 B, ns per box | same thread frees | another thread frees |
|---|---|---|
| | 12.5 | 13.6 |

| 1 M result rows | ns per row | allocations |
|---|---|---|
| clone, then serialize | 40.9 | 1,000,024 |
| serialize borrowed into a reused buffer | 10.4 | 0 |

- **Freeing on another thread costs almost nothing here** (13.6 against 12.5 ns), where glibc on the VM paid 17 times. Allocator behaviour is a
  property of the allocator, not of the hardware lesson.
- The arena now builds faster than a box per string (13.1 against 19.6 ns) as well as freeing for nothing; on the VM it only saved the free.
- **Padding pays most on short strings:** a copy of 1 to 15 bytes goes from 9.1 to 0.78 ns. An exact copy pays for a length it cannot
  predict: at a constant 8 bytes it costs 2.5 ns. Test the padding, not the speed: an over-read past the buffer is silent until it is not.
- A fresh 64 MiB buffer costs 1.7 times a reused one (2.6 on the VM), and both are about 20 to 30 times faster than there.

## Not done

A multi-threaded arena (one per worker, merged), `jemalloc` or `mimalloc` comparison (needs a dependency), `madvise` and huge pages, an allocator that tracks a per-query memory limit (see PostgreSQL memory contexts in the plan), and `calloc` page reuse on macOS.
See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
