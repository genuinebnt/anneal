# cb-allocator-lab

Five allocators and the tools to test them. Each is small enough to read in one sitting, and each is checked by a fuzzer that
models what a correct allocator may and may not do.

- `bump`: a bump arena. An allocation is a pointer add; everything is freed at once by `reset`. No destructors run.
- `typed`: a typed arena that does run destructors, in `Drop`.
- `sizeclass`: 16 size classes (16 B to 2 KiB) over 64 KiB slabs, intrusive free lists, a `GlobalAlloc` for one thread.
- `threaded`: `TcAlloc`, the size classes behind a per-thread cache that trades batches of 32 blocks with a locked central pool.
- `model` and `canary`: a fuzzer with a model of live ranges, and a wrapper that puts guard bytes around every block.
- `dropglue`: drop order, `forget`, `ManuallyDrop`, leak and reclaim, and a panic-safe partial array.
- `fragment`: internal and external waste under two-phase and churn workloads.

## Run it

```sh
cargo run --release -p cb-allocator-lab     # eight tables, about 20 seconds
cargo test --release -p cb-allocator-lab    # 47 checks, about 1 second
```

## What the run shows

One x86-64 cloud VM, Linux with glibc. Nothing was run on a Mac or on Windows.

| Question | Result |
|---|---|
| Alloc and free, 16 to 2,048 B: system, size class, thread cache, bump | 7 to 27, 4.5, 4.3 to 7, 3 to 8 ns |
| 100 allocations then 100 frees, 1,024 B | 30 to 45 ns system, 6 to 9 ns for ours |
| Four threads, 100 live blocks each | 25 ns system, 9 ns thread cache |
| Same test, cache limit of 64 blocks instead of 128 | 104 ns at four threads: the lock is hit on every cycle |
| 1,000,000 blocks allocated on one thread, freed on another | 400 to 450 ns system, 58 to 160 ns ours |
| Linked list of 1,000,000 nodes: `Box` against bump | 27 against 5 ns per node |
| 40 B blocks then 70 B blocks | 39% of reserved memory idle: the freed 48 B blocks cannot be reused |
| Churn of 5,000 live blocks, 16 to 2,000 B | 11% unused, 15% lost to rounding |
| Fuzzing | system, size class and thread cache pass; a deliberately broken allocator is caught |

## Mistakes the first versions made

- The first thread cache moved blocks to the central pool one at a time under the lock. Each move touched a block that another
  core had last written. At two threads it was 5x slower than the system allocator. Linking blocks into batches of 32 made
  the move a pointer swap, and a cache limit above the working set removed the lock from the loop.
- A tautological fragmentation assertion passed regardless of the result. It was replaced by exact figures.
- The `Broken` test allocator was nonsense code and passed only by luck. It now has one precise bug that the fuzzer must find.

## What was not run

- No comparison with jemalloc, mimalloc or snmalloc.
- macOS and Windows: `TcAlloc` relies on thread-local destructors and `System` for large blocks; neither was exercised there.
- Slabs are never returned to the operating system.
- The 2-thread and 4-thread timings come from a shared VM and vary between runs; the ordering did not.
