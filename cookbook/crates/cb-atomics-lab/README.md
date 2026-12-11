# cb-atomics-lab

Atomics measured and built. Six modules and a folder of assembly, each checked by an oracle rather than by "it did not crash".

- `litmus`: store buffering and message passing, run for hundreds of thousands of rounds on two threads, counting the
  outcomes the memory model forbids or allows.
- `cost`: every atomic operation and ordering timed on one thread, then four counters under contention: shared `fetch_add`,
  shared compare-and-swap loop (with its failures counted), per-thread padded shards, per-thread adjacent shards.
- `futex`: a three-state mutex and a sequence-number condition variable on the Linux `futex` call, with every system call
  counted, and a spin lock for comparison.
- `tagged`: a lock-free stack on indices whose head carries a change counter, with the ABA interleaving scripted step by step.
- `seqlock`: a sequence lock on atomic words, with a stress test that counts torn reads.
- `spsc`: a single-producer single-consumer ring in three layouts: adjacent indices, padded indices, padded with cached indices.
- `asm/orderings.rs`: one function per operation and ordering, compiled for x86-64 and AArch64 by `tests/asm_orderings.rs`.

## Run it

```sh
cargo run --release -p cb-atomics-lab     # seven tables, about 40 seconds
cargo test --release -p cb-atomics-lab    # 25 checks, about 6 seconds
```

## What the run shows

One x86-64 cloud VM with 4 vCPUs. Nothing was run on AArch64: its assembly was generated and read, not executed.

| Question | Result |
|---|---|
| Store buffering, both loads read 0, per 200,000 rounds | Relaxed 5,600 to 49,700; Release and Acquire 13,000 to 50,500; SeqCst 0; Relaxed plus `fence(SeqCst)` 0 |
| Message passing with `Relaxed`, flag seen and data missing | 0 in 1,000,000 rounds: x86 hides it |
| Cost on one thread | load 0.3 to 0.4 ns; store 0.5; `SeqCst` store 6.8; `fetch_add` 6.5 for every ordering; `SeqCst` fence 6.7; `Acquire` fence 0.15 |
| Shared counter, 4 threads | `fetch_add` 100 ns, CAS loop 267 ns (0.36 failed attempts per success), padded shards 6.5 ns |
| Adjacent shards, 4 threads | 119 ns: false sharing costs as much as sharing |
| Lock and increment, 4 threads | std 627 ns, futex 210 ns, spin 713 ns; one thread: 12, 12, 7 ns |
| Futex system calls, 1 thread | 0 waits and 0 wakes in 500,000 locks |
| Condvar ping-pong | 12.7 µs per hand-off, two context switches |
| ABA, scripted | Untagged: stale pop succeeds, stack becomes `[1, 2]`. Tagged: it fails, stack stays `[0, 2]` |
| ABA, 4 threads moving 64 nodes | Untagged lost or duplicated a node in 10 of 10 runs; tagged in 0 of 10 |
| Seqlock | 51 million checked reads, 0 torn; 207 million unchecked reads, 17 million torn |
| Reader cost with a writer running | seqlock 0.6 ns, `RwLock` 348 ns, `Mutex` 291 ns |
| SPSC ring, ns per item | adjacent 11 to 38, padded 17 to 34, cached 8 to 14 |

## Mistakes the first versions made

- None of the tests failed on the first run, which is a reason to doubt them. The checks that prove the tests can fail are
  the ones that expect a bad outcome: store buffering with `Release` must show, the untagged stack must corrupt, the
  unchecked seqlock read must tear.
- A seqlock written with plain reads would have been undefined behaviour in Rust. The words are `AtomicU64` with `Relaxed`
  accesses, and the order comes from two fences.
- The first draft of the lock table built one lock per thread. It had to share one lock to measure contention.

## What was not run

- No AArch64 hardware. On AArch64 the `Relaxed` message-passing test can fail; that is the reason to run it on the M4.
- No Windows. The futex module falls back to `yield_now` there, which is correct and slow.
- No `loom` or Miri run on these structures.
- The SPSC table varies run to run on a shared VM. Padding alone did not give a reliable gain; cached indices did.
- The seqlock reader table has the writer sleep 20 µs between writes, which favours the seqlock. Under a continuous writer
  its readers retry (2.9 million retries in 500 ms in the stress run).
- Hazard pointers have a recipe elsewhere; none was built here.
