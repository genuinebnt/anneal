# cb-contention-and-scheduling

Where threads wait, and what to do about it. Four modules.

- `tls`: what a `thread_local!` access costs (const, lazy, with a destructor), and a counter that counts privately and flushes to
  a shared total in batches, on a threshold, on thread exit and on request.
- `pool`: a shared-queue pool and a work-stealing pool (a deque per worker behind its own lock) on the same batches of tasks.
  Fine and coarse tasks, equal and heavy-tailed, dealt evenly or all to one worker. Every run is checked against a sequential sum.
- `exec`: a small async executor, a task that only yields and records the gap between its polls, and hogs that block it. Two
  repairs: yield on a budget, and run the blocking call on its own thread.
- `queueing`: an exact simulation of a queue. Head-of-line blocking against a FIFO, per-connection queues, a second server, a
  bulkhead and time slicing, then what a full queue should do (grow, drop newest, drop oldest, block the producer).

## Run it

```sh
cargo run --release -p cb-contention-and-scheduling     # six tables, about 60 seconds
cargo test --release -p cb-contention-and-scheduling    # 22 checks, about 1 second
```

## What the run shows

One x86-64 cloud VM with 4 vCPUs. The simulations are exact; the thread experiments are timings on a shared machine, best of three.

| Question | Result |
|---|---|
| Thread-local access: const `Cell`, lazy `Cell`, with a destructor, shared atomic | 0.53, 0.88, 1.36, 5.97 ns |
| Hot counter, 4 threads: `Mutex`, `AtomicU64`, thread-local batch | 546, 103, 5.0 ns per increment |
| Pools, 2 µs tasks, 4 workers | shared 3.6x, stealing 3.6x |
| Pools, 100 ns tasks, 4 workers | shared 0.4x, stealing 0.9x, stealing from a skewed start 0.2x |
| Pools, 50 µs tasks, skewed start, 4 workers | stealing 3.9x, shared 3.0x |
| Ticker gap, 1 worker: no hog, blocking hog, budgeted hog, off-thread hog | 0.2, 5,112, 51, 0.2 µs at the median |
| Two workers, two blocking hogs | ticker gap 3.7 ms at the median: both workers held |
| Light jobs' p99 behind a 5 ms job: FIFO, queue per connection | 4,863 and 4,991 µs |
| The same with a second server, a bulkhead, 100 µs time slices | 77, 99, 211 µs |
| 100 µs slices with a 20 µs switch cost | p50 93 µs, p99 335 µs; the heavy job's p99 rises from 5.1 ms to 7.2 ms |
| 125% load, cap 50: unbounded, drop newest, drop oldest | p99 125 ms, 6.4 ms, 5.4 ms; 950 dropped by both bounded drops |
| Block the producer, cap 50 | p99 6.4 ms in the queue; the producers waited 56 ms per job on average |

## Mistakes the first versions made

- The first hog never returned to the executor, so the ticker ran once in 400 ms. That measured a bug in the test, not a
  blocked task. A realistic hog handles one request per turn, then awaits the next.
- The first head-of-line test expected a queue per connection to fix the problem. In the exact simulation it did not: one
  server cannot interrupt a 5 ms job, whatever order the queue is in. The test now asserts that, and the fixes that work.
- The blocked-producer latency was first measured from the intended arrival, which included the producer's own wait. The wait
  is now reported separately.

## What was not run

- The pool deques are `Mutex<VecDeque>`, not a lock-free Chase-Lev deque. Contention on a lock-free deque would be lower.
- No comparison with `rayon` or Tokio on the same tasks.
- The executor has one shared queue and no timers; Tokio's has per-worker queues and a LIFO slot.
- macOS and Windows were not run. Thread scheduling and timer behaviour differ, and the 5 ms sleeps may round differently.
