# Rust and performance engineering: coverage matrix and build plan

Audit of 2026-12-11 (master at `69600395`). Question from the owner: is the Rust and performance material missing anything a strong
intermediate-to-advanced Rust and performance engineer needs? Companion to [DB_INTERNALS_COVERAGE](DB_INTERNALS_COVERAGE.md). Nothing
was built; the owner picks from section 4.

## 1. Method and limits

- **Read:** `content/tracks/*` (names, problem counts, `track.toml`), `docs/CURRICULUM.md` §5, §6, §6.1 (what each track plans),
  `docs/PROGRESS.md` (what merged), `docs/RUST_CONCEPTS_AUDIT.md`, `cookbook/projects/08_performance_and_hpc.md`,
  `cookbook/paths/tracks/02, 03, 05`, `cookbook/TOOLING.md`, and the file lists of `cookbook/examples/{perf,memory,concurrency,async,unsafe_ffi,hpc,os_and_storage,networking,patterns,language}`
  and `cookbook/crates`.
- **Keyword counts** (`no_std`, `NUMA`, `PGO`, `perf stat`, ...) were used to find absences. A count only says a word appears; it does not
  say the topic is taught. Rows marked *(not read)* rest on a recipe's file name and README, not on its code.
- **Not done:** no recipe was compiled or run (`cookbook/check.sh`); no external source was fetched (containers here cannot reach most
  sites). The references in section 5 are from memory and unverified. Per the course standard, check each before linking.
- **Out of scope here:** the Rust S2/S3 and D9/D12 rebase (another thread); finishing C1, C2 and C4 is already planned in
  `CURRICULUM.md` and is only listed, not re-argued.

## 2. What exists

| Layer | State |
|---|---|
| Graded tracks (`content/tracks`) | Perf: **F2** data layout 14 (done), **F3** memory 4 of 14, **F4** hashing 8 of 16, **F5** CPU tricks 4 of 14, **F7** I/O 3 of 10. **F1 (measure) and F6 (concurrency performance) have no problems.** Concurrency: C1 4 of 22, C2 2 of 16, **C3 7 of 14**, C4 3 of 26, C5 3 of 12, C11/C12 async runtime 10 + 7, C6 none. Systems: Y2 unsafe 3 of 16, Y3 FFI 4 of 10, Y5 testing 2 of 14, Y6 wasm 2, L10 macros 1 of 12, S11 mem/ptr/alloc none. |
| Perf grading | `CURRICULUM.md` §6.1 grades by layout asserts, allocation counters, assembly and relative timing. `PROGRESS.md` (2026-11) lists F1 and F6 as deferred for "the Docker runner or perf grading". The runner has some `[perf]` code (`crates/runner/src/project.rs`); I did not check it end to end. The Miri check exists in the runner (commit `84edf2ad`). |
| Cookbook recipes | `perf/` 14 (bench harness, counting allocator, cache locality, false sharing, SoA, branches and vectorization, matmul, inlining and codegen, fast hashing, bufwriter), `memory/` 4, `concurrency/` 27 (litmus tests, ABA, epoch/hazard, RCU, seqlock, MPMC, work stealing), `async/` 10 (futures by hand, wakers, cancel safety), `unsafe_ffi/` 7, `hpc/` 6 (stencil, scans, sample sort, MPI model, roofline), `os_and_storage/` 15 (mmap, io_uring *model*, syscalls, scheduler, virtual memory). |
| Cookbook crates | `cb-simd-intrinsics` (10 kernels, scalar / portable / NEON / SSE2 / AVX2), `cb-vector-distance-kernels-simd`, `cb-sparse-kernels-spmv-csr`, `cb-no-std`, `cb-macros` + `cb-macros-demo` (derive, attribute, function-like with syn 2), `cb-cdylib-c-abi`, `cb-mini-async-runtime`, `cb-wasm-binary-interpreter`, `cb-metrics-prometheus-histograms-load-testing`, `cb-build-script`, `cb-features-workspace`. |
| Briefs | `projects/08` has eight perf projects (benchlab, strfast, gemm, scanfast, colscan, allocs, onebrc, pipeq). They are specs the owner builds. No graded problem and no reference crate exists for any of them (checked by name in `cookbook/crates`). |
| Field guides | `TOOLING.md` (cargo-bloat, cargo-llvm-lines, cargo-show-asm, flamegraph, samply, `panic = "abort"`), `DEPLOYMENT.md` (`strip`, debug info), `SYSTEMS_READING.md` (Drepper on memory, NUMA). |

Strengths: layout, data structures for speed, atomics and lock-free, async internals, unsafe data structures. All of them have both a recipe and graded
problems, or at least a recipe with tests.

## 3. Coverage matrix

Priority: **P1** blocks a credible "performance engineer" claim; P2 clear value; P3 nice to have. "Graded" means a problem in `content/tracks`.

| # | Area | What exists | Gap | Priority |
|---|---|---|---|---|
| 1 | **Profiling workflow** (`perf stat/record`, flamegraphs, samply, dhat/heaptrack, reading counters) | Tool list in `TOOLING.md`; `perf_checklist` and `bench_harness` mention tools; project 8.5 asks for `perf stat` counters | No recipe that teaches the loop: pick a workload, capture, read a flamegraph, name the top frame, fix, re-measure. No graded F1. Nothing on frame pointers, `debug = 1` for symbols, inlined frames, or off-CPU time | **P1** |
| 2 | **Benchmarking methodology** | `bench_harness` (calibration, median, MAD, `black_box`); brief 8.1 | Coordinated omission is covered, but only on a virtual clock (`cb-metrics-prometheus-histograms-load-testing`: closed-loop vs back-filled, Little's law, M/M/c); nothing measures a real server or a real function this way. No instruction-count benchmarking for CI (cachegrind or similar, the "iai" idea); no frequency-scaling or noisy-neighbour detection; no regression gate | **P1** |
| 3 | **Memory hierarchy: caches, TLB, NUMA, huge pages, prefetch** | `cache_locality`, `false_sharing`, `data_layout`, `cache_line_distance`, `virtual_memory_sim`; Drepper in the reading list | No pointer-chasing latency ladder that finds L1/L2/L3/DRAM sizes; no TLB reach or huge-page experiment; NUMA only in the 8.8 brief and one comment in the morsel crate; no first-touch or thread pinning lesson. Prefetch is in the crate keyword search only | **P1** |
| 4 | **Concurrency performance (F6)** | Recipes for false sharing, sharded counters/maps, spin and park, seqlock, RCU; C3 builds 7 lock-free structures | F6 has no graded problem. Missing as problems: contention scaling curves, `Condvar` vs spin vs park, thundering herd, lock-free latency histogram, rayon granularity. C6 (rayon) not written | **P1** |
| 5 | **Unsafe and the memory model** | Y2 3 problems (array-vec, mini-vec, linked list); atomics litmus recipe; loom; Miri in runner; Stacked/Tree Borrows mentioned in 5 cookbook files | 13 of 16 Y2 problems missing, in particular the planned "aliasing rules", "UB via aliasing under Miri", "spot the unsound safe API", provenance and `UnsafeCell`. The audit's "write the SAFETY comment" exercises are unwritten. Miri grading already exists, so these are cheap to grade | **P1** |
| 6 | **Allocators** | F3: typed arena, generational slab, interner, buddy; recipes: bump, slab, size-class, counting allocator | Planned and not written: `GlobalAlloc` wrapper, object pool with `Drop`, `Bytes`-style refcounted slices, zero-copy parser (0 allocs). No comparison of system vs jemalloc/mimalloc, no thread-local cache and cross-thread-free lesson as graded work, no fragmentation measurement | P2 |
| 7 | **SIMD** | `cb-simd-intrinsics` (strong); F5 `swar-memchr`; vector-distance crate | Only 1 graded SIMD-adjacent problem (SWAR). `std::arch` with runtime detection, portable SIMD (`std::simd`; I believe still nightly-only, **verify**), `target-cpu`, alignment and tail handling, reading the asm for `fma`/`pshufb` have no graded problem | P2 |
| 8 | **Compile time and binary size** | `cargo-bloat`, `cargo-llvm-lines`, `panic = "abort"`, `strip` named in `TOOLING.md` and `DEPLOYMENT.md` | No recipe or problem: monomorphization bloat and the inner-fn trick, `cargo build --timings`, incremental and linker choice, `opt-level = "z"`, LTO / codegen-units trade-offs, build-script cost. Planned in F1 (build settings), unwritten | P2 |
| 9 | **PGO, BOLT, LTO** | One mention in `inlining_codegen` and `perf_checklist` | No hands-on recipe. Only worth doing with a real workload (brief 8.7 or a log scanner) | P3 |
| 10 | **no_std and embedded** | `cb-no-std` (const-generic stack and ring, `fmt::Write` buffer, bump arena, `core` / `alloc` / `std` split) | No peripheral ownership (singleton pattern), interrupts and critical sections, `static mut` replacement, panic handler, linker script and memory map, `embedded-hal` style traits, DMA buffers. `RUST_CONCEPTS_AUDIT.md` already calls it "a separate track if wanted". Can be done on the host with a simulated register file | P2 |
| 11 | **FFI** | Y3 4 problems (CString, repr(C), callback, opaque handle); `ffi_c_interop`, `cb-cdylib-c-abi`, `ffi-and-extern-c` concept | Panics across the boundary, `bindgen` or `cbindgen` wrapper, error-out-parameter conventions, calling Rust from Python or C as a shared library; 6 of 10 Y3 planned problems missing | P2 |
| 12 | **Syscalls and OS interfaces** | Recipes: `syscalls_portable`, `process_pipes_signals`, `mmap_files`, `io_uring_model`, `kqueue_epoll_raw`, `zero_copy_sendfile_splice` | S10 (time, env, processes) and S11 (mem, ptr, alloc) are unwritten. No raw `libc` syscall wrapper exercise, no real `io_uring` (model only), no `epoll` edge-versus-level lesson as a problem. The sandbox may block some of this (check the runner's seccomp/network rules before planning) | P2 |
| 13 | **Async** | C5 (block-on, mini-executor, oneshot), C11/C12 (runtime prep and capstone, 17 problems), 10 recipes, `cb-mini-async-runtime` | Strong. Remaining: C4 (3 of 26) already planned. Not covered: async fn in traits and RPITIT as a problem (*one keyword hit*), `tokio-console` and `tracing` for async stalls, async drop and `select!` cancel in a graded Fix problem beyond the one that exists | P3 |
| 14 | **Proc macros** | `cb-macros` + demo (derive, attribute, function-like, syn 2, quote); `macro_rules` recipe; L10 has 1 of 12 | Few graded problems. A proc-macro crate cannot run in the normal problem harness (needs its own crate, and the runner needs `syn`, `quote`, `proc-macro2` vendored: **unverified whether it has them**). Option: graded exercises over `proc_macro2::TokenStream` as a plain library, tested on strings | P2 |
| 15 | **Type-system tricks** | L4, L5 (22 and 16 problems), recipes: typestate (two), `hrtb_gats`, `phantomdata_typed`, `const_and_generics_advanced`, `type_erasure_vtable`, `sealed`/extension traits (*not read*) | Thin as problems: variance and drop-check puzzles, sealed traits, GAT lending iterator, const-generic matrix dimensions, trait-object upcasting, specialization-free tricks, `impl Trait` capture rules (edition 2024 has a recipe). L6 closures and L7 enums unwritten | P3 |
| 16 | **Concurrency models** | Actors, structured concurrency, channels, CSP-style `select`, thread pool with stealing, rayon recipe | Graded: C1 and C2 part-done (known). Not covered anywhere: STM, deterministic scheduling of tests (loom exists), thread-per-core designs (`monoio`/`glommio` style, share-nothing) | P3 |
| 17 | **Perf capstones** | `CURRICULUM.md` §6.1 lists five capstones; `projects/08` has eight briefs | None is graded, none has a reference. Briefs 8.3 (gemm), 8.4 (scanfast), 8.7 (onebrc) and 8.8 (pipeq) would each exercise rows 1 to 4 and 7 | P2 |
| 18 | **Hashing and DB-flavoured structures (F4)** | 8 of 16: bloom, consistent hash, count-min, LRU arena, open addressing, trie, range queries, union-find | Planned and missing: SwissTable-style control bytes, radix sort, roaring-style bitmap, skiplist memtable, CLOCK buffer pool. Several have recipes (`radix_partitioned_hash_join`, `cb-hash-and-bitmap-indexes`), so only the graded problem is missing | P2 |
| 19 | **I/O and serialization (F7)** | 3 of 10 (itoa, posting-list codec, JSON wire format) | WAL record format with CRC and torn-write recovery, columnar versus row encoding, serde borrowing, `bytemuck`; WAL has a recipe (`wal_append_log`) | P2 |
| 20 | **Production observability** | `tracing_logs.rs`, `cb-metrics-prometheus-histograms-load-testing` | B6 unwritten. Not covered: continuous profiling, heap profiling in production, eBPF-style tracing (probably out of scope for Rust-only content) | P3 |
| 21 | **WebAssembly** | Y6 (2 problems), `cb-wasm-binary-interpreter`; the app itself runs Neovim in wasm | Wasm as a compile target: `no_std` plus size tuning, `wasm-bindgen` boundary cost, linear memory and `memory.grow`, WASI. The owner listed it as remaining | P3 |
| 22 | **Testing for performance and correctness** | Y5 2 of 14, `shrinking`, `testing_patterns`, `model_checker_for_concurrent_code`, `testing-unsafe-code` page | Fuzzing as problems (`cargo-fuzz` has 10 cookbook mentions, 0 in tracks), property tests of concurrent structures, deterministic simulation (a crate exists), perf regression tests | P2 |

## 4. Build plan, in order

Each item says what it builds, where it goes, and how it is graded. None needs the owner's input to start except the three marked **ask**.

**Batch A: make "measure first" teachable (rows 1, 2, 3). P1.**
1. *Cookbook recipe `perf/profiling_workflow`* plus a short guide page: one deliberately slow program (a log scanner) taken through `perf stat`, flamegraph, one fix, re-measure, with the commands and the expected shape of each output. No timing assertions; the test asserts the fix keeps output identical.
2. *Cookbook recipe `perf/memory_hierarchy`*: pointer-chasing ladder, stride sweep, TLB and huge-page experiment, first-touch and affinity (Linux `sched_setaffinity` behind `cfg`). Output is a table the learner reads, not a pass/fail timing. NUMA needs a multi-socket machine, so make that part a guided "read this output" section and say so.
3. *Cookbook recipe `perf/real_latency_measurement`*: take the virtual-clock lab's ideas to a real thread-pool server on loopback (open-loop generator, histogram, stall injected), plus an instruction-count benchmark that is stable on a noisy CI machine.
4. *Graded F1* (6 to 8 problems), counter-graded only: count allocations in a hot loop, bounds-check elimination read from asm, the `black_box` benchmark that measures nothing, inner-fn monomorphization bloat counted in symbols. This needs the `[perf]` runner support; **check it first** (ask-free; if it is not ready, build the recipes and defer F1).

**Batch B: concurrency performance and unsafe depth (rows 4, 5). P1.**
5. *Graded F6* (8 problems, after C3): false sharing with `repr(align)` (layout-graded, so no timing), per-thread sharded counter, spin-then-park, lost-wakeup Fix, lock-free histogram, seqlock. Timing only for 3x or larger wins.
6. *Finish Y2* with Miri-graded problems: aliasing violation fix, unsound safe API (spot it), `UnsafeCell` cell from scratch, provenance with `ptr::addr` and strict-provenance APIs (**verify** the current stable names), `MaybeUninit` partial init, and writing SAFETY comments. Y2 written 3 of 16, so there is room for 8 to 10.
7. *C6 rayon* (4 to 8 problems) once the runner has `rayon` vendored (**unverified**).

**Batch C: capstones and the unwritten halves of F tracks (rows 6, 7, 17, 18, 19). P2.**
8. Reference crates for briefs 8.3, 8.4 and 8.8 with tests; keep them out of the graded set.
9. F3 remainder (`GlobalAlloc` wrapper, object pool, `Bytes` slices), F4 remainder (SwissTable control bytes, radix sort, roaring bitmap, CLOCK buffer pool), F7 remainder (WAL record with CRC, columnar encode), F5 remainder (runtime-dispatched SIMD, prefix sums).

**Batch D: breadth (rows 8, 10, 11, 12, 14, 22). P2.**
10. *Compile time and binary size* guide plus F1 build-settings problems.
11. *Embedded on the host*: a simulated peripheral crate, then exercises for singleton ownership, critical sections, interrupt-safe queues and a `no_std` driver. **Ask** whether the owner wants embedded at all; it is not in the interview plan.
12. *Proc-macro exercises over `TokenStream`* in L10 (and a note on runner crate support). **Ask**: needs `syn` and `quote` vendored in the runner image.
13. *Finish Y3, S10, S11* and add fuzzing exercises to Y5.

**Deferred (P3): rows 9, 13, 15, 16, 20, 21.** Wasm as a target, PGO and BOLT, observability, STM and thread-per-core, async-trait corners. Revisit after batch A to C. **Ask** before any of them.

Suggested first pick if the owner wants only one: **batch A, items 1 to 3.** They are recipes (no runner work), they unblock the existing project briefs, and they fill the single biggest hole: the course teaches layout and structures well but not the workflow that tells you which one to apply.

## 5. Sources to check before linking (none fetched)

Listed from memory so a later session can verify them. Do not link until each returns 200 and says what is claimed here.

- The Rust Performance Book (nnethercote). *Profiling, build settings, compile times, heap allocations.*
- *Rust Atomics and Locks* (Mara Bos), the online edition. *Memory ordering, building a channel and an `Arc`.*
- The Rustonomicon. *Aliasing, layout, `Drop` check, unwinding.*
- The Embedded Rust Book and the Embedonomicon. *Singleton ownership, `no_std`, linker scripts.*
- Brendan Gregg on `perf` and flamegraphs. *Counter and call-stack reading.*
- Drepper, "What Every Programmer Should Know About Memory" (already in `SYSTEMS_READING.md`; its link was not rechecked).
- Gil Tene on coordinated omission, and the HdrHistogram project. *Open-loop measurement.*
- Miri's README on Stacked Borrows and Tree Borrows. *Which model is the default today: check the repo, it changes.*
- Rust reference on `std::simd` / `portable_simd` tracking issue. *Whether it is still unstable.*
- The One Billion Row Challenge repository (the 8.7 brief's source), and the `ripgrep` and `memchr` write-ups by BurntSushi.

## 6. Housekeeping found

- `projects/08` says "🔜 = planned, not written yet" but marks nothing with it; the eight projects are all briefs. State that once at the top.
- `CURRICULUM.md` §6.1 plans F1 to F7 at about 92 problems (its §10 table); 33 are written across F2, F3, F4, F5 and F7 (14 + 4 + 8 + 4 + 3). Counts are in section 2.
- `HANDOFF.md` §6.0 is dated 2026-09-27 and says "one agent at a time, D11, D7, F2"; `PROGRESS.md` is the live record.
