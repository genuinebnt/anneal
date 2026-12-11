# Rust performance topics: checklist and build plan

Written 2026-12-11 from the owner's topic list. It extends [RUST_PERF_COVERAGE](RUST_PERF_COVERAGE.md) (the earlier audit and its
22-row matrix); read that for the track-level gaps. This file answers a narrower question: for each of the owner's 56 topics,
what is in the repo, and what will be built so each one has **detailed examples, realistic use cases and proper measured, tested code**.

## 1. How the status was found, and what to distrust

- Evidence is file names and READMEs under `cookbook/examples`, `cookbook/crates`, `content/tracks`, plus keyword counts. A keyword hit is
  not teaching. Rows say **recipe** (a file named for the topic), **graded** (a problem in `content/tracks`), **mention** (keyword only).
- Nothing was compiled or run for this audit. No external source was fetched (containers cannot reach most sites). Every reading link
  in section 5 is unverified and stays unlinked until a session with web access checks it.
- Box key: `[x]` has a recipe or problem that covers it properly; `[~]` partly (the gap is named); `[ ]` missing or mention only.
- Two ambiguous words in the list: "TLS" is read as **thread-local storage** (transport TLS exists in `cb-tls-handshake-x509-der` and is
  not what is meant), and "profile guard optimizations" as **profile-guided optimization (PGO)**. "kpoll" is read as epoll and kqueue.
  "locks and pointers" is read as locks plus atomic pointers (`AtomicPtr`, tagged pointers). Say if any reading is wrong.

## 2. Checklist

Rows marked 🪟 also have a part that needs the owner's Windows machine. Rows marked 🍎 have a part that cannot be tested on the cloud VM (no hardware counters, x86-64 only, no macOS tools) but can on the owner's MacBook Pro M4. Section 7 lists exactly what to run there.

### A. Measuring and reading the machine
- [~] 1. 🍎 🪟 Profiling and benchmarking on Linux, macOS and Windows. **Phase 1 added** the harness, rank test, histogram, open-loop load, regression gate and an ablation profile (`cb-perf-measure`); still missing: a `perf record` and flamegraph session, samply, and hands-on macOS and Windows. *Before phase 1:* `TOOLING.md` lists flamegraph and samply; `bench_harness` has median and MAD. No `perf stat` counters, no Instruments (macOS) or ETW/WPA (Windows) workflow, no instruction-count benchmark for noisy CI. F1 has no problems.
- [x] 2. 🍎 🪟 Assembly inspection. **Phase 2a (`cb-asm-reading`)** reads 14 functions on four targets. **Phase 1 added** `asm::facts_of` (bounds check, vector instructions, calls, per architecture) with a worked example of a hoisted check; side-by-side x86-64 and AArch64 reading is phase 2a. *Graded plumbing exists* (`[perf] asm = true`, `asm::function`, `calls`, `uses_simd` in the runner prelude) but no problem uses it yet; `cargo-show-asm` is named in `TOOLING.md`. No recipe teaches reading it.
- [x] 3. Inlining. *Recipe:* `perf/inlining_codegen`. No measured `#[inline]` / `inline(never)` / `#[cold]` study; F1 planned, unwritten. **Phase 2 (`cb-codegen-lab`):** three hints measured and read in the assembly, plus `#[cold]` shrinking the hot function from 26 to 8 instructions.
- [x] 4. Bounds-check elimination. Keyword in 60 cookbook files, so it is used, but no recipe asserts "this loop has no `panic_bounds_check`" in the asm. **Phase 2 (`cb-codegen-lab`):** seven slice reads; the check is free in sequential loops and in a gather (5%, within noise).
- [x] 5. Monomorphization. Mentioned in `type_erasure_vtable` and others; no symbol-count or bloat study (the inner-fn trick). **Phase 2 (`cb-codegen-lab`):** symbol counts: the inner-function trick made code larger until `#[inline(never)]` was added.
- [x] 6. Static vs dynamic dispatch. *Recipe* `language/dyn_vs_generic`, *graded* L4. Gap: a hot-loop measurement with the asm shown (planned in F1).
- [x] 7. LTO. **Phase 1 measured** fat LTO with one codegen unit and `panic = "abort"` (build 5x longer, binary 10% smaller). Thin LTO and a program where LTO changes speed are phase 2. **Phase 2 (`cb-codegen-lab`):** thin and fat LTO built and timed on a two-crate project: no gain there.
- [x] 8. PGO. Two mentions. No `cargo-pgo` or manual `-Cprofile-generate` flow. **Phase 2 (`cb-codegen-lab`):** the four-step PGO flow runs (needs `rustup component add llvm-tools`); no gain on that project.
- [x] 9. Cargo flags (`opt-level`, `codegen-units`, `panic`, `debug`, `strip`, LTO). **Phase 1** (`profiles.rs`): one program built six ways, with build time, size and run time. `target-cpu` is phase 2.
- [~] 10. 🍎 Target CPU features. `cb-simd-intrinsics` does runtime detection; `target-cpu=native` effect is only mentioned. **Phase 2:** `x86-64` vs `x86-64-v3` measured (1.9x on an in-cache integer loop); AArch64 and `apple-m4` remain.

### B. CPU and memory hierarchy
- [x] 11. 🍎 **Phase 3 (`cb-memory-hierarchy`):** a latency ladder that reads 48 KiB and 2 MiB off the curve, and a stride table. Caching (CPU caches). *Recipes:* `cache_locality`, `cache_line_distance`. No latency ladder that finds L1/L2/L3/DRAM, no stride sweep.
- [x] 12. Cache lines and false sharing. *Recipes:* `false_sharing`, `cache_line_distance`. Graded: only a layout problem; the counter that stops scaling is F6 (unwritten).
- [~] 13. 🍎 **Phase 3:** sorted against unsorted, 10x, with the branchless form (timing, no counters). Branch prediction and branchless code. *Recipe:* `branches_vectorization`. F5 branchless problems planned, unwritten. No sorted-vs-unsorted demonstration with counters.
- [x] 14. **Phase 3:** 1 to 1,024 distinct functions, 8.5 to 19.4 ns per call; hot/cold splitting is text only. Instruction cache. Appears only in a project brief. Nothing on code size, hot/cold splitting or inlining's i-cache cost.
- [x] 15. 🍎 **Phase 3:** first touch measured (1.1 µs per fault), TLB reach and `madvise` huge pages measured and verified in `smaps_rollup`. Page faults and TLB misses. `virtual_memory_sim` is a simulation; `TLB` appears in 6 files. Nothing measures a real fault, TLB reach or huge pages.
- [~] 16. 🍎 SIMD and auto-vectorization. *Crate* `cb-simd-intrinsics` (the quality bar). One graded problem (`swar-memchr`).
- [x] 17. memchr. *Graded* `swar-memchr`; *crate* `cb-simd-intrinsics` find/count byte. Gap: compare with the `memchr` crate's approach, in a table.

### C. Data layout and bytes
- [x] 18. Struct packing. *Recipe* `struct_packing`; *graded* F2 (`fix-packed-zip-header`, `shrink-a-price-level`).
- [x] 19. **Phase 4:** the four layouts' sizes and offsets asserted. Alignment and padding, `repr(C)`. *Recipes* `data_layout`, `repr_layout_ffi`; *graded* F2, Y3 `repr-c-header`.
- [x] 20. **Phase 4:** slice cast and an `extern "C"` call through an `f64` pointer, both tested. `repr(transparent)`. 5 cookbook mentions, no focused example of why it matters for FFI and newtypes' ABI.
- [x] 21. **Phase 4:** AoS against SoA against a hot pair, 7x at 2 million orders. Data-oriented design. *Recipes* `data_layout`, `matmul_optimization`; *graded* `particles-as-arrays`, `split-hot-from-cold`.
- [x] 22. **Phase 4:** `SmallStr`, 15 against 45 to 61 ns, no allocation; small-vector not done. Small string and small vector optimization. *Recipe* `small_string_inline`; *graded* `inline-small-strings`, `inline-edge-lists`.
- [x] 23. **Phase 4 (`cb-layout-and-zero-copy`):** owning, borrowing and byte parsers with a shared oracle and exact allocation counts (8 against 0 per line); in-place cast of binary records. (F3 and F7 graded problems are phase 12.) Zero-copy parsing and deserialization. *Recipes:* `http1_parser`, `zero_copy_sendfile_splice` (the latter is networking). F3 zero-alloc parser and F7 serde-borrowing are planned and unwritten.
- [x] 24. **Phase 4:** `from_utf8`, `is_ascii` first and a byte-loop oracle compared on three inputs; no SIMD validator written. Binary parsing and byte-level work over UTF-8. `cb-simd-intrinsics/src/utf8.rs` (ASCII prefix), `cb-packet-parsing-checksums`. No graded problem; no `from_utf8` vs unchecked vs SIMD comparison.
- [~] 25. **Phase 9 (`cb-hash-tables`):** a Swiss table and a linear-probing table, both fuzzed against `HashMap`. Custom data structures and tweaks. F4 has 8 of 16 problems; the rest are planned.
- [x] 26. **Phase 9:** Fx, Fold, FNV and SipHash on speed, avalanche and spread; a HashDoS against Fx (quadratic, 49x slower at 16,000 keys). Fast non-cryptographic hashing. *Recipe* `fast_hashing`; *graded* `open-addressing-map`. The `BuildHasher` problem is unwritten; no HashDoS demo.
- [x] 27. **Phase 9:** control bytes, 7-bit tags, SSE2 and portable SWAR group probes, triangular probing, tombstones with the neighbour rule; 2x slower than `std` on lookups, unexplained gap noted. Swiss table layout. One mention in `implement_std_from_scratch_hashmap_and_string`. A control-byte table probed with SIMD is planned for F4 and unwritten.

### D. Allocation, unsafe and drop
- [x] 28. **Phase 5:** bump arena against `Box` (27 against 5 ns per list node) and a typed arena that runs destructors. Arena allocators, bumpalo, typed arena. *Recipes* `bump_arena_allocator`, `arena_ids`; *graded* `typed-arena`, `generational-slab`.
- [x] 29. **Phase 5 (`cb-allocator-lab`):** `GlobalAlloc` size-class and thread-caching allocators, a model-based fuzzer, a canary wrapper, fragmentation tables, cross-thread free. Custom allocators. *Recipes* `size_class_allocator`, `slab_generational`, `counting_allocator`; *graded* `buddy-allocator`. No `GlobalAlloc` wrapper problem, no thread-local cache and cross-thread-free, no fragmentation measurement.
- [x] 30. Unsafe optimizations (`get_unchecked`, `set_len`, `assume`). Y2 has 3 of 16. No "measure what the unsafe bought" study; the honest answer is often "nothing". **Phase 10 (`cb-unsafe-codegen`):** measured, tested, lesson written.
- [x] 31. **Phase 5:** `TypedArena` chunks and `PartialArray` panic safety. `MaybeUninit`. *Recipe* `maybeuninit_fixedvec`; *graded* `array-vec`.
- [x] 32. `Pin`, `NonNull`, `NonZero*`. *Recipes* `pin_projection`, `nonnull_linked_list`; *graded* `unsafe-linked-list`, F2 `four-byte-optional-index` (niche). Gap: `NonZeroUsize` appears in only 4 files.
- [x] 33. Type erasure. *Recipes* `type_erasure_vtable`, `any_event_bus`. No cost measurement (vtable call vs inline) and no graded problem. **Phase 10 (`cb-unsafe-codegen`):** measured, tested, lesson written.
- [x] 34. **Phase 5:** drop order, `needs_drop` table, `forget`, `ManuallyDrop`, leak and reclaim, panic during fill. Drop glue, `ManuallyDrop`, `mem::forget`. *Recipes* `drop_raii`, `std_mem_replace_take_swap_forget`. No `needs_drop`, `drop_in_place`, leak-and-reclaim study.
- [x] 35. Pointer aliasing and `noalias`. `unsafecell_cells`, borrowck recipes. Nothing shows the codegen difference `&mut`'s no-alias promise makes, or what Miri's aliasing models reject. **Phase 10 (`cb-unsafe-codegen`):** measured, tested, lesson written. Miri not run (no nightly here); `unsound` feature examples are for it.

### E. Atomics, locks and queues
- [x] 36. Atomics. *Recipe* `atomics_ordering`, `own_arc_refcount`; *graded* C3 (7 problems).
- [x] 37. 🍎 **Phase 6 (`cb-atomics-lab`):** store-buffering and message-passing litmus tests with counts, and the x86-64 and AArch64 assembly of every ordering (tested; AArch64 not run). Memory ordering. *Recipes* `memory_ordering_litmus`, `model_checker_for_concurrent_code`. Gap: the same litmus compiled for x86 vs ARM, shown in asm.
- [x] 38. 🍎 **Phase 6:** `fence(SeqCst)` between relaxed operations forbids store buffering (0 in 1,000,000); costs 6.7 ns against 0.15 for `Acquire`. Memory fences. `fence(` appears in 16 files; no focused recipe on `fence` vs ordered operation.
- [x] 39. **Phase 6:** shared `fetch_add`, CAS loop (0.36 failures per op at 4 threads), padded and adjacent shards. CAS and sharding. *Recipes* `sharded_map`, `concurrent_counters_and_statistics`, `concurrent_hashmap_designs`. F6 graded scaling problem unwritten.
- [x] 40. **Phase 6:** scripted ABA interleaving and a 4-thread stress (untagged corrupted 10 of 10 runs). ABA problem. *Recipe* `lockfree_stack_aba`, `epoch_hazard_pointer_reclamation`; *graded* `index-stack`.
- [~] 41. Hazard pointers. *Recipes* `epoch_hazard_pointer_reclamation` (932 lines), `read_copy_update_and_hazard_patterns`. No graded problem.
- [x] 42. **Phase 6:** seqlock on atomic words, 0 torn in 51 million reads, 17 million torn when unchecked. Sequential locks. *Recipe* `seqlock_and_priority_inversion`. No graded problem (F6).
- [x] 43. **Phase 6:** three-state mutex and sequence-number condvar on `futex`, every system call counted. Futex. Named in 5 files, but there is no recipe that builds a mutex or condvar on `futex` wait and wake (the `std` and `parking_lot` core).
- [x] 44. **Phase 6:** SPSC ring in three layouts, cached indices 2 to 3x faster. Ring buffers, SPSC and MPSC queues. *Recipes* `spsc_ring_buffer`, `mpmc_bounded_queue`, `mpmc_queues_michael_scott_and_combining`; *graded* `spsc-ring`, `bounded-mpmc`.
- [x] 45. **Phase 6:** index-and-tag head packed in one `AtomicU64`, spin lock, futex mutex. Locks and pointers. *Recipes* `locks_deadlocks`, `mutex_condvar_channel`; *graded* C1. `AtomicPtr` and tagged pointers have no focused example.
- [x] 46. Threads. *Recipes* `threads_channels`, `shared_state`, scoped threads in `std_tour`; *graded* C1.
- [x] 47. **Phase 7 (`cb-contention-and-scheduling`):** access cost of const, lazy and `Drop` thread-locals; a batched counter 5 ns against 103 for an atomic at 4 threads; the scoped-thread destructor trap. TLS (thread-local). `thread_local!` is used in 42 files; no recipe on its cost, const-init, destructors, or per-thread caches in an allocator.
- [x] 48. **Phase 7:** shared-queue and stealing pools compared at 100 ns, 2 µs and 50 µs tasks, dealt and skewed, checked against a sequential sum. Work-stealing schedulers. *Recipe* `thread_pool_work_stealing` (766 lines), `rayon_data_parallelism`. No graded problem; no scaling measurement against a single shared queue.
- [x] 49. **Phase 7:** a blocking call stalls an executor for 5 ms; a 50 µs budget and `spawn_blocking` each repair it; preemption simulated with switch costs. Cooperative vs preemptive scheduling. `scheduler_policies`, `cb-mini-async-runtime`. No recipe that shows a blocking call starving an async executor and a budgeted yield fixing it.

### F. I/O and the network
- [x] 50. **Phase 8 (`cb-io-amortization`):** exact call counts (cross-checked with `strace -c`) for per-record, buffered and vectored writes and reads; one call costs 65 ns. Amortized syscalls. *Recipes* `bufwriter`, `buffered_io_internals`; F7 has 3 of 10 problems. No measured syscall count (`strace -c` style) for per-byte vs buffered vs vectored I/O.
- [x] 51. **Phase 3:** `mmap` against `read` and `MAP_POPULATE` on a 256 MiB cached file; `read` won 2.4x. `mmap`. *Recipe* `mmap_files`. No fault-cost or `madvise` measurement; the planned F3 mmap scanner is unwritten.
- [x] 52. 🍎 **Phase 8:** an `epoll` echo server against thread-per-connection, and a hand-written `io_uring` (no-op 158 to 18 ns by batching; reads checked against `pread`). `kqueue` on the M4 remains. Async I/O, io_uring, epoll. *Recipes* `kqueue_epoll_raw`, `mio_event_loop`, `io_uring_model` (a model, not the kernel interface), `cb-mini-async-runtime`. No real submission ring; sandbox support unchecked.
- [x] 53. **Phase 8:** `sendfile` and `copy_file_range` against a read and write loop at three buffer sizes: no gain file to file in the page cache, and the table says why. A copy to a real socket was not run. Zero-copy networking. *Recipe* `zero_copy_sendfile_splice`. No measured copies-per-byte comparison.
- [x] 54. **Phase 7:** exact simulation of HOL blocking (a queue per connection does not help; a second server, a bulkhead and time slices do) and four backpressure policies. Head-of-line blocking and backpressure. `bounded_channel`, `cb-tcp-congestion-control-sim`, `cb-mini-http-server-thread-pool`. HOL appears mainly in database and disk files; no single-queue vs per-connection-queue demo.

### G. Expert skills (added after the owner said the goal is to become a low-level performance engineer)
- [~] 55. 🍎 🪟 Hardware-counter profiling (**phase 1** wrote `counters.rs` on `perf_event_open` and tests it, but the machine that built it has no PMU, so no counter table was ever produced; run it on hardware): `perf stat/record`, cycles vs instructions (IPC), cache and branch misses, top-down microarchitecture analysis (frontend bound, backend bound, bad speculation, retiring). No recipe.
- [~] 56. 🍎 🪟 **Phase 2b:** the lesson has a step table and a Linux session (written from documentation, not run; macOS and Windows rows marked unverified). Profiler tour by platform: flamegraph and samply (Linux), Instruments (macOS), VTune and uProf (x86 vendors), ETW and WPA (Windows). `TOOLING.md` names two of them.
- [~] 57. **Phase 2b:** cachegrind instruction counts (run); dhat, heaptrack and callgrind not yet. Heap and call-graph profiling: dhat, heaptrack, cachegrind and callgrind (instruction-exact, so stable on noisy machines).
- [x] 58. 🍎 🪟 **Phase 2a:** `cb-asm-reading`, with the AArch64 and Windows listings generated on the VM and compile-checked, not run. Reading x86-64 and AArch64 assembly side by side: calling conventions, addressing modes, flags vs compare-and-branch, how the same Rust loop lowers on each. Only the runner's asm helpers exist.
- [x] 59. **Phase 2a:** `handwritten.rs` has `asm!` popcount and 128-bit add for x86-64 and AArch64, tested against the portable result. Writing and tweaking assembly: `core::arch::asm!`, `global_asm!`, intrinsics vs inline asm, when to stop at intrinsics. Nothing in the repo.
- [~] 60. 🍎 SIMD across ISAs (**phase 2a** shows the same sum loop as SSE2 and NEON, 4 lanes each; AVX-512/SVE remain): SSE2, AVX2 and NEON are covered by `cb-simd-intrinsics`; AVX-512 and SVE (and their downclocking and portability cost) are not.
- [x] 61. 🍎 **Phase 2a:** the lowering table (acquire, release, seq-cst, `fetch_add`, CAS; LSE, outline atomics, Apple) is in the lesson; a runtime test of the weak-memory effect still needs the Mac. Atomics and memory-model lowering: the same `Ordering` as `mov`/`lock` ops on x86 (TSO) and as `ldar`/`stlr`/`dmb`/LSE `cas` on ARM; why a bug can appear only on ARM. Litmus tests exist (`memory_ordering_litmus`); the lowering does not.
- [x] 62. 🍎 **Phase 2b (`cb-microarch-lab`):** dependency chains, store forwarding, line splits and branch history measured, with `llvm-mca` predictions; `uiCA`, uop-cache and i-cache pressure and SMT not done. Microarchitecture: pipelines, ports, uops, latency vs throughput, dependency chains, store forwarding, alignment, frontend stalls (decode, uop cache, i-cache), branch predictor behaviour; `llvm-mca` and `uiCA` to predict before measuring.
- [~] 63. 🍎 🪟 Benchmarking rigor (**phase 2b** adds the instruction-count mode with cachegrind and the calibrated-clock method for a machine with no PMU; **phase 1** covers noise, median and MAD, rank test, minimum effect, pinning, environment probe, regression gate; `criterion` comparison and an instruction-count mode with `valgrind --tool=cachegrind`, which is installed here, remain): noise and variance, `criterion` statistics, instruction-count benchmarks (`iai`-style), CPU pinning, frequency scaling and turbo, SMT, warmup and outliers, why a result may not transfer between machines.
- [~] 64. The worked workflow as a repeatable drill (**phase 2b** adds predict-with-mca then measure; **phase 1** is one full loop: contract, measure, ablate, fix, test against the oracle, gate; more workloads are needed): hypothesis, measure, read the asm, predict with mca, tweak, re-measure, write down the before and after.

Not in the owner's list but implied by "profiling and benchmarking": a regression gate. It is folded into phase 1.

Count: rows 1 to 54 cover the owner's 56 topic lines (hashing and Swiss table are separate rows; "threads" and "locks" share two rows); rows 55 to 64 are the skills.
Totals (64 rows) before phase 1: `[x]` 16, `[~]` 31, `[ ]` 17. After phase 2: `[x]` 22, `[~]` 31, `[ ]` 11.

## 3. The quality bar

Existing recipes the new work is held to (read them before writing):

- **`cb-simd-intrinsics`**: one scalar reference, several variants, every variant checked against the reference on seeded inputs, a GB/s table, a README with a reading order, the honest result (what did *not* win) and a footgun list.
- **`cb-mini-async-runtime`** (47 tests) and **`cb-wasm-binary-interpreter`**: a small real implementation with tests that pin behaviour.
- **`examples/concurrency/epoch_hazard_pointer_reclamation.rs`** (932 lines) and **`thread_pool_work_stealing.rs`** (766 lines): single files with a long header (use cases, failure modes, reading), a working design, and checks including stress runs.
- **`cb-compiler-tools`** / **`cb-compiler`**: differential tests against an oracle.

Rules every new perf recipe follows (the "proper code" the owner asked for):

1. **A use case first.** The header names a real system that has this problem (for example the log scanner, a metrics hot path, an order book) and the symptom a reader would see.
2. **A reference implementation (the oracle)**, obviously correct and slow. Every optimized variant is checked against it on seeded and random inputs, including the edge cases that break the trick (empty, one byte, unaligned tail, 2^k boundaries).
3. **A measurement, not a claim.** Timing tables print median and spread over repeated runs, with `black_box`. Where the effect should be large and stable, a test asserts the *direction* with a wide margin. Where it is machine-dependent (cache sizes, TLB, huge pages), the output is a table the reader interprets and the test asserts only that the table was produced and correct. The README says what each number should look like and why it may not on your machine.
4. **A counter where timing is noisy**: allocation counts, instruction counts, `perf_event_open` counters on Linux (skipped with a stated reason elsewhere), symbols in the asm.
5. **The honest negative**: each recipe records at least one variant that did not help, and why.
6. **Concurrency recipes** run under `loom` or the in-repo model checker where the state space is small, and under a stress test where it is not. Unsafe recipes pass Miri where Miri can run them.
7. **Layout:** crate `cookbook/crates/cb-<name>` with `src/`, `README.md` (run commands, reading-order table, what to expect), `cargo test --release` green, listed in `tools/cookbook/outline.json` so a page is generated, and run `cookbook/check.sh`. Never run prettier; 4-space indent.
8. **Portability:** Linux x86_64 and aarch64 are the targets (cloud runner, owner's Mac under OrbStack). macOS and Windows are covered by guide text plus `cfg`-gated code that compiles there; anything OS-specific is behind `cfg` with a stated fallback.

Size: a crate of 1,500 to 4,000 lines and 25 to 60 tests, 2 to 4 days of work each, is the bar. A recipe the size of a file (400 to 900 lines) is only for a single idea.

## 3b. Skills ladder (how the phases make you the expert)

Topics are what you know; this is what you can do. Each rung is a hands-on drill with real before and after numbers and asm, in the cookbook style, and each phase below says which rung it trains. A rung is not done until you can do it on a program you have not seen.

1. **Measure honestly** (rows 1, 63): control noise (pin a core, fix frequency or note turbo, warm up, repeat), report median and spread, and know when a 3% difference is noise. Instruction counts when time is too noisy.
2. **Profile to find the cost** (rows 55 to 57): `perf stat` first (IPC, misses), then a sampling profile and flamegraph, then the platform tool. Name the top frame and say which top-down category it is in before touching code.
3. **Read the asm** (rows 2, 58): find the hot loop, count instructions, spot bounds checks, spills, scalar vs vector, in both x86-64 and AArch64. Drill: given Rust and asm, say which is which.
4. **Predict** (row 62): estimate cycles per iteration from latency, throughput and dependency chains, check with `llvm-mca` and `uiCA`, then measure. Learn where the prediction fails (cache misses, branches, store forwarding).
5. **Tweak** (rows 3 to 10, 13, 16): change one thing (layout, a branch, an accumulator count, an inline hint, a flag), re-read the asm, re-measure. Keep a lab notebook line for each: hypothesis, change, result.
6. **Write low-level code** (rows 59, 60): intrinsics first, `asm!` only when needed; AVX2 vs NEON; runtime dispatch.
7. **Reason about the memory model across ISAs** (rows 37, 61): same source, different lowering, different bugs.
8. **Run the whole loop on a real workload** (row 64): the capstone drill in phase 12's end, using an open-source style program such as a log scanner or order book.

## 4. Build plan

Order is by dependency (measure before optimizing; layout before allocators; atomics before contention) and value (the first four gaps are what a performance engineer is hired for). Sizes: S is about 1 day of agent work, M about 2, L about 4.

| Phase | Crate or recipe | Covers rows | What it demonstrates and measures | Size |
|---|---|---|---|---|
| **1 (done)** | `cb-perf-measure` | 1, 2, 9, 10 | A deliberately slow log scanner taken through measure, find, fix, re-measure. Harness: warmup, median, MAD, coordinated-omission-aware open-loop mode; `perf_event_open` counters on Linux (cycles, instructions, cache misses, branch misses; skipped with a message elsewhere); an instruction-count mode for noisy CI; a regression gate. Cargo-profile experiment table (`opt-level`, `codegen-units`, `panic`, `debug`, `target-cpu`) built by actually invoking cargo on a tiny crate in a temp directory. Asm helper that reports bounds checks and vector instructions for a named function. README has the Linux, macOS and Windows tool matrix. The sources are unverified and flagged. Oracle: the scanner's output is identical in every variant. | L |
| **2 (done)** | `cb-codegen-lab` | 3, 4, 5, 6, 7, 8, 10 | Inlining, bounds-check elimination, monomorphization and dispatch, each shown three ways: the source, the asm facts a test asserts (no `panic_bounds_check` after `chunks_exact`, symbol counts before and after the inner-fn trick, `dyn` call vs inlined), and the timing. LTO and PGO as scripted experiments that build the same program several ways and print size and time. Honest negative: where `#[inline(always)]` made it slower. | L |
| **2a (done)** | `cb-asm-reading` | 2, 58, 59, 60, 61 | Twelve small Rust functions (sum loop, bounds-checked index, `memchr`, branchy vs branchless, a `fetch_add`, `Acquire` load, `compare_exchange`, a `dyn` call, a `u128` multiply, a float reduction) each shipped with checked-in x86-64 and AArch64 asm and a table of what differs: calling convention, addressing modes, flags vs `cbz`/`cmp`+`b.cond`, `lock xadd` vs LSE `ldadd`, `ldar`/`stlr`. A test regenerates the asm for the host and asserts the named facts (no `panic_bounds_check`, `ldar` present, etc.), skipping with a message for the other ISA. Hand-written `asm!` kernels (rdtsc/`cntvct` read, a popcount, an add loop) with the intrinsic version as oracle. Drill questions with answers in the README. Cross-ISA asm needs the target installed: **check `rustup target list --installed` first**, else ship the files and verify on the host only. | M |
| **2b (done)** | `cb-microarch-lab` | 55, 56, 57, 62, 63, 64 | Dependency-chain vs independent-accumulator sums (latency vs throughput, 1/2/4/8 accumulators), store-forwarding stall, misaligned and cache-line-split loads, branch predictor on patterns of different period, uop-cache and i-cache pressure, SMT and frequency effects noted. Each experiment prints measured cycles per iteration beside the `llvm-mca` and `uiCA` prediction (tools run if installed, otherwise stored outputs are shown and labelled stored). A profiler guide page with a worked `perf stat`, top-down, flamegraph, samply, cachegrind session per OS; Instruments, VTune, uProf and ETW sections are text and labelled unverified because this environment cannot run them. | L |
| **3 (done)** | `cb-memory-hierarchy` | 11, 12, 13, 14, 15, 51 | Pointer-chasing latency ladder that recovers L1/L2/L3/DRAM sizes; stride sweep; false-sharing scaling curve; sorted vs unsorted branch demo with branch-miss counters; real page faults (first touch, `madvise`, huge pages where permitted, `mmap` vs `read`); code-size and i-cache effect of over-inlining. Output is tables; tests check the pointer-chase permutation is one cycle and that every kernel agrees. NUMA is a read-the-output section only. | L |
| **4 (done)** | `cb-layout-and-zero-copy` | 17, 18, 19, 20, 21, 22, 23, 24 | Order-book and log-record workloads in AoS vs SoA vs packed, `repr(C)`/`packed`/`transparent` sizes asserted with `size_of`/`align_of`, small-string and small-vec, a borrowing parser (0 allocations, counted) vs an owning one, UTF-8 validation in three ways, a `bytemuck`-style cast with alignment checks. Oracle: owning parser vs borrowing parser on random and malformed input. | L |
| **5 (done)** | `cb-allocator-lab` | 28, 29, 30, 31, 34 | A `GlobalAlloc` wrapper, bump arena with typed handles, size classes, a thread-local cache with cross-thread free, fragmentation after a churn workload, drop-glue and leak/reclaim with `ManuallyDrop`; each allocator is fuzzed against a model that tracks live ranges and checks no overlap. Measures allocs per request and throughput vs the system allocator. | L |
| **6 (done)** | `cb-atomics-lab` | 36, 37, 38, 39, 40, 41, 42, 43, 44, 45 | Orderings with litmus tests under `loom`; fences; tagged pointers and `AtomicPtr`; a futex-based mutex and condvar (Linux `libc` syscall behind `cfg`, parking fallback); SPSC and MPSC rings with a stress oracle; seqlock; hazard pointers. Measures cost of `Relaxed`/`Acquire`/`SeqCst` and CAS vs `fetch_add` under contention. | L |
| **7 (done)** | `cb-contention-and-scheduling` | 12, 39, 46, 47, 48, 49, 54 | A metrics hot path that stops scaling at 2 threads, fixed by sharding and thread-locals; shared-queue vs work-stealing pool scaling curve; a blocking call starving an executor, fixed with a budget; head-of-line blocking on one queue vs per-connection queues, with bounded channels and a backpressure policy. Measures throughput and p99 with the phase 1 harness. | L |
| **8 (done)** | `cb-io-amortization` | 50, 51, 52, 53 | Per-byte vs buffered vs vectored writes with syscall counts; an epoll loop; a real `io_uring` ring if the sandbox allows it (**check first**, otherwise keep the model and say so); `sendfile`/`splice` vs copy loop. Oracle: byte-identical output. | M |
| **9 (done)** | `cb-hash-tables` | 25, 26, 27 | Fx/ahash-style vs SipHash with a HashDoS input; an open-addressing table with SwissTable control bytes and a SIMD group probe (portable plus `cfg` SSE2/NEON); load-factor and probe-length statistics. Oracle: `std::collections::HashMap` under random operations. | M |
| **10 (done)** | `cb-unsafe-codegen` | 30, 32, 33, 35 | `Pin`, `NonNull`, `NonZero` niches; type erasure with a vtable vs generics (cost table); the `noalias` effect shown in asm; what Miri's aliasing model rejects, with the unsound versions kept as `#[should_panic]`-style Miri-only examples. | M |
| **11** | extend `cb-simd-intrinsics` | 10, 16, 17, 24 | Add a UTF-8 validator variant, `memchr`-style two-byte search, and a `target-cpu` table. Already has the harness. | S |
| **12** | Graded problems | F1, F6 and Y2 remainder, plus the planned F3, F4, F5, F7 rows | Using the existing `[perf]` support (`release`, `asm`, `count_allocs`). One stage per commit, each problem with visible and hidden tests and a wrong solution. | L (spread) |

Phase 1 needs no runner change: it is a cookbook crate and a guide page. Phase 12 needs none either, since `[perf]` already provides release builds, the counting allocator and asm helpers; what the runner lacks is `perf_event_open` (the sandbox may deny it) and vendored `memchr`, `bumpalo`, `hashbrown` and similar crates, which problems that use them would need.

Do phases 1, 2, 2a, 2b, 3 first. They are the largest gap and everything after reuses the harness.

## 5. Sources to verify (none fetched)

Do not link until each is checked. The Rust Performance Book; *Rust Atomics and Locks*; the Rustonomicon; Drepper, "What Every Programmer Should Know About Memory"; Brendan Gregg on `perf` and flame graphs; the `cargo-show-asm`, `cargo-pgo` and `samply` READMEs; Apple's Instruments documentation and Microsoft's Windows Performance Analyzer documentation (for the macOS and Windows rows); the `hashbrown` and `memchr` source and BurntSushi's write-ups; Intel and Arm optimization manuals for branch and cache behaviour; the Linux man pages for `futex(2)`, `perf_event_open(2)`, `io_uring_setup(2)`, `madvise(2)`.

## 6. Progress log

- **Phase 1, done:** `cookbook/crates/cb-perf-measure` (12 modules, 51 tests) and the lesson page `content/cookbook/lessons/systems/cb-perf-measure.toml`. Numbers in the lesson come from one run on a 4-core cloud VM with no PMU. Not done from the phase 1 list: a `perf record` and flamegraph session and a cachegrind instruction-count mode (both planned for phase 2b with the profiler guide), and the checklist rows above that stay `[~]`.
- A change to `tools/cookbook/outline.json` shifts the `order` of every later generated page by one. Without the owner's guide files the converter cannot run here, so the page and the shifted orders were written by the same code the converter uses (`write_page`, `read_crate`), and a full run of the converter should leave them unchanged.

- **Phase 2, done:** `cookbook/crates/cb-codegen-lab` (5 modules, 17 tests) and its lesson. Findings that changed the plan: bounds checks, inlining hints, LTO and PGO were worth almost nothing on the measured workloads; data order, one concrete type and `target-cpu` were worth 5x, 7x and 1.9x. The mono lesson needed `#[inline(never)]`, found by the test failing.

- **Phase 2a, done:** `cookbook/crates/cb-asm-reading` (14 functions compiled for Linux x86-64, Windows x86-64, Linux AArch64 and Apple silicon; 12 tests; hand-written `asm!` popcount and 128-bit add) and its lesson. Facts the tests pin: calling conventions, scaled addressing, `cmov`/`csel`, `mulq` vs `mul`+`umulh`, `popcnt` absent on baseline x86-64, and the lowering of acquire, release and seq-cst plus `lock xadd`/`cmpxchg` vs `ldadd`/`casal`, libcalls, and `ldxr/stxr`. The AArch64 and Windows listings were generated and compile-checked here and never run. Totals after 2a: 26 done, 30 partial, 8 open.

- **Phase 2b, done:** `cookbook/crates/cb-microarch-lab` (12 unit tests and 4 effect tests) and its lesson. Measured on one core with no PMU, in cycles from a calibrated clock (3.82 GHz): 1 vs 8 `f64` accumulators 2.00 vs 0.37 cycles per element, with 13% fewer instructions for a loop 5x faster; failed store forwarding 21 cycles vs 0.8; a split load 13 vs 6; branch period 8 vs random 1.6 vs 13.2. `llvm-mca` got the shape right and the add latency twice too long for this core. Totals: 27 done, 32 partial, 5 open. Not done from the 2b plan: `uiCA`, uop-cache and i-cache pressure, SMT and frequency effects, and a real `perf` session.

- **Phase 3, done:** `cookbook/crates/cb-memory-hierarchy` (15 unit and 7 effect tests) and its lesson. Measured: L1 1.5 ns, L2 4.9 ns, L3 32 to 170 ns and noisy, memory 175 to 245 ns; stride 16 is 13x stride 1; a page fault is about 1.1 µs; huge pages hold a 64 MiB page walk at 5.6 ns against 16 ns; four threads on one line were 36x slower in throughput; 1,024 functions cost 2.3x one. Three of my own mistakes are kept in the doc comments: node offsets that crowded cache sets (it looked like a TLB cost), a stride that wrapped into the cache, and a false-sharing test with plain stores that showed nothing (unexplained). Totals: 31 done, 30 partial, 3 open. Not done: counters (cache-miss counts), NUMA (text only), `madvise` effects on macOS.

- **Phase 4, done:** `cookbook/crates/cb-layout-and-zero-copy` (23 unit and 6 effect tests) and its lesson. Measured: four layouts of one struct are 16, 24, 16 and 14 bytes; 48-byte structs scan 7x slower than split arrays at 2 million orders; `SmallStr` builds 3 to 4x faster with no allocation; an owning parser makes 8 allocations a line against none and runs 2.9x slower; a cast in place reads records 3x faster than copying; `from_utf8` is 20 to 35x faster than a byte loop on ASCII. The bytes parser's lead over borrowing did not repeat (52 and 95 ns), and the docs say so. Not done: a SIMD UTF-8 validator, small-vector, `serde` borrowing (F7). Totals: 34 done, 27 partial, 3 open.

- **Phase 5, done:** `cookbook/crates/cb-allocator-lab` (37 unit, 7 fuzz and 3 global-allocator tests) and its lesson. Measured: size-class and thread-cache fast paths 4.3 to 4.6 ns against 7 to 27 for the system allocator; a bump list 5 against 27 ns per node; a thread cache with a limit below the working set was 104 ns at four threads against 28 for the system, and 8.7 ns with the limit raised; cross-thread frees 58 to 159 against 400 to 450 ns; a phase change from 40 B to 70 B blocks left 39% of reserved memory idle. The first thread cache moved blocks one at a time and was 5x slower than the system at two threads. Not done: jemalloc and mimalloc comparisons, returning slabs, macOS and Windows runs. Totals: 36 done, 25 partial, 3 open.

- **Phase 6, done:** `cookbook/crates/cb-atomics-lab` (22 unit and 3 assembly tests) and its lesson. Measured: loads and `Release` stores 0.3 to 0.5 ns, every locked instruction 6.5 to 8 ns; four threads on one counter 100 ns against 6.5 for padded shards; adjacent shards 119 ns; an untagged stack corrupted in 10 of 10 runs; seqlock readers 0.6 ns against 290 to 350 for locks; cached SPSC indices 2 to 3x faster; padding alone not reliably. `Relaxed` message passing showed nothing on x86, as expected. Not done: AArch64 and Windows runs, `loom` and Miri, hazard pointers. Totals: 40 done, 22 partial, 2 open.

- **Phase 7, done:** `cookbook/crates/cb-contention-and-scheduling` (22 tests) and its lesson. Measured: thread-local const access 0.53 ns against 5.97 for an atomic; four threads on a counter 103 ns against 5 for a thread-local batch; a shared queue and stealing both scale at 2 µs tasks (3.6x at four workers), neither at 100 ns, and stealing from a skewed start at 100 ns runs 5x slower than one worker; a blocking hog turns a ticker's 0.2 µs gap into 5 ms, and a 50 µs budget gives 51 µs; in the exact simulation a queue per connection does not remove head-of-line blocking (p99 4,863 against 4,991 µs) while a second server (77), a bulkhead (99) and time slices (211) do. Not done: a lock-free deque, `rayon`/Tokio comparison, macOS and Windows runs. Totals: 44 done, 19 partial, 1 open.

- **Phase 8, done:** `cookbook/crates/cb-io-amortization` (11 tests) and its lesson. Measured: a system call 65 ns; 1,000,000 small writes 197 ns each unbuffered, 11 with a 64 KiB buffer, with call counts agreeing with `strace -c`; vectored writes of small records slower than buffering; `sendfile` and `copy_file_range` no faster than read and write for a page-cache file copy; `epoll` 3.5x faster than thread-per-connection at 128 connections with 9.6 events per wait; a hand-written `io_uring` no-op 158 ns at batch 1 and 18 at batch 64, and 4 KiB cached reads 15 to 20% faster batched. Not done: `kqueue`, IOCP, `O_DIRECT`, a copy to a real network link. Totals: 47 done, 16 partial, 1 open.

- **Phase 9, done:** `cookbook/crates/cb-hash-tables` (18 tests, three mutation checks) and its lesson. Measured: Fx 5 ns per 8 bytes but all keys `i * 4096` in one bucket and a 49x slower insert at 16,000 hostile keys; a miss at 86% load visits 26 slots in linear probing and 2.4 groups in the Swiss table; hits at a million slots tie; our table is about 2x slower than `std` on 1,000,000 lookups and the SSE2 group is slower than SWAR on inserts, both not fully explained. Not done: `hashbrown` and `ahash` as crates, a NEON group, string keys. Totals: 49 done, 15 partial, 0 open.

- **Phase 10, done:** `cookbook/crates/cb-unsafe-codegen` (24 checks) and its lesson. Measured: unchecked indexing, `set_len` and `NonZero` divide bought nothing measurable; `unwrap_unchecked` 2.8x on a trivial loop; `Option<NonZeroU32>` scan 3x faster than `Option<u32>`; enum vs `dyn` vs generic dispatch table; `noalias` shows in the asm (3 vs 5 instructions) but not in timing. Miri not run.

## 7. What needs the MacBook Pro M4 (🍎)

The cloud VM is x86-64 (Xeon with AVX2 and AVX-512), has no performance-monitoring unit, shows no clock or turbo settings, and cannot run macOS or Windows tools. The M4 is AArch64 with NEON, 16 KiB pages, weaker memory ordering and real counters. Everything marked "write here" can be written and run on the VM; the Mac step is what proves it on the other architecture. Nothing here has been run on the Mac.

| Phase | Item | Why the VM cannot show it | What to do on the M4 |
|---|---|---|---|
| 1 (merged) | `asm.rs` facts on AArch64 | The `is_simd` lane test (`v0.4s`) and the call detection for `bl` are written but never ran | `cargo test --release -p cb-perf-measure asm`; fix any threshold that differs |
| 1 (merged) | `counters.rs` | There is no `perf_event_open` on macOS, and the VM has no PMU. The module returns "unavailable" on both | Use Instruments (CPU Counters, Time Profiler) on the scanner; a macOS counter backend (`kpc`, private) is out of scope, say so in the lesson |
| 1 (merged) | `env.rs` pinning and probe | macOS has no core pinning on Apple silicon, only QoS classes | Check the probe output and add a QoS note; confirm `pin_to_cpu` returns the documented error |
| 1 (merged) | Scanner and Cargo-profile tables | Numbers are from an x86 VM | Run the demo; add an M4 column to the lesson tables |
| 2 | Assembly facts and `target-cpu` on AArch64 | The tests assert x86-64 facts (vector registers, `pmulld`) | Run `cb-codegen-lab` tests; `target-cpu=native` and `apple-m4`; PGO needs `rustup component add llvm-tools` |
| 2 | AVX-512 vs NEON | The Mac has no AVX-512; the VM has it | AVX-512 write and run on the VM; NEON on the Mac |
| 2a | x86-64 and AArch64 assembly side by side | The VM generated the AArch64, Apple and Windows listings (targets installed) but nothing can run | Run the `asm!` kernels and the fact tests natively; check `ldar`/`stlr` and LSE (`ldadd`, `cas`) lowering |
| 2b | Cycles per iteration, `llvm-mca` against measurement | No counters; `uiCA` is x86 only | `llvm-mca -mcpu=apple-m4` against measured time; store-forwarding and dependency-chain experiments |
| 3 | Cache and TLB ladder, page faults | The VM hides cache sizes; macOS pages are 16 KiB and there is no `MAP_HUGETLB` | Run the ladder; record L1, L2 and the SLC sizes; compare with 4 KiB pages on the VM |
| 5 | `cb-allocator-lab` on macOS and Windows | Only Linux with glibc was run. `TcAlloc` relies on thread-local destructors and `System` for large blocks | Run its 47 tests and the cross-thread table on the M4 and on Windows; compare with the system allocator there |
| 6 | Litmus tests and `cb-atomics-lab` on AArch64 | Message passing with `Relaxed` cannot fail on x86 | Run `cargo test --release -p cb-atomics-lab` and the litmus table on the M4; expect a nonzero count for `Relaxed` message passing. Compile `asm/orderings.rs` for `apple-m4` and read the `fetch_add` output. |
| 7 | `cb-contention-and-scheduling` on macOS and Windows | Timer granularity and thread scheduling differ; the 5 ms sleep rows and the pool curve depend on both | Run `cargo run --release -p cb-contention-and-scheduling`; compare tables 3 and 4 |
| 8 | `kqueue` event loop and the write and copy tables on macOS | `epoll` and `io_uring` are Linux only; macOS system-call cost and page-cache behaviour differ | Add a `kqueue` reactor beside `reactor.rs`, rerun tables 1 to 5 on the M4 |
| 9 | `cb-hash-tables` NEON group and the 2x gap to `std` | The VM has no counters, so the SSE2 insert slowdown and the lookup gap are unexplained; AArch64 has no SSE2 | On the M4 add a NEON `Group`, rerun table 4 and 5, and use Instruments to find the stall |
| 10 | Miri on nightly over the `unsound` feature examples; AArch64 asm and timing for `asm/noalias.rs` | No Miri or nightly in the cloud VM; the M4 shows the AArch64 codegen for real |
| 5 to 7 | Memory-ordering litmus tests, atomics cost, false sharing line size | x86 is strongly ordered, so reorderings that ARM allows never appear; the M-series cache line is 128 bytes | Run the litmus tests many times and count the outcomes forbidden on x86; measure false sharing at 64 and 128 bytes |
| 8 | `io_uring` | Linux only, so the Mac cannot run it. The VM can only if the sandbox allows it | Mac: `kqueue` path. VM: real `io_uring` if permitted, otherwise the model |
| 10 | `noalias`, Miri | Miri runs on both; the asm difference needs both | Compare the AArch64 asm of the `&mut` example with x86-64 |

The agent that builds on the Mac should start with the phase 1 and 2 rows, because the later phases reuse those instruments.

### Windows machine (🪟)

The owner also has a Windows machine. These items need it, and nothing here has been run on Windows.

| Phase | Item | What to do on Windows |
|---|---|---|
| 1 (merged) | `env.rs`, `counters.rs`, `rusage.rs` | They compile to the "not available" branch. Check that `cargo build -p cb-perf-measure` succeeds on `x86_64-pc-windows-msvc`, since `libc` is Unix-only in the manifest |
| 1 | Thread pinning | Add `SetThreadAffinityMask` behind `cfg(windows)` and test it with `GetCurrentProcessorNumber` |
| 1 | Profiling tour | Record the scanner with Windows Performance Recorder, open it in Windows Performance Analyzer (CPU Usage Sampled), and add the steps and screenshots to the lesson |
| 1 and 2b | Hardware counters | Intel VTune or AMD uProf on the scanner, if the CPU is Intel or AMD; note that Windows counters are often blocked inside virtual machines too |
| 2 | Cargo profiles and LTO | The profile table on MSVC (`link.exe`, PDB debug info instead of DWARF), with `lld-link` as an alternative |
| 2a | x86-64 assembly with the Windows x64 calling convention | Compare the Windows x64 and System V conventions in the same functions: argument registers, shadow space |
