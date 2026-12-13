# cb-dbperf-prefetch-interleave

Hiding memory latency in lookups. Crate 2 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `prefetch` | one portable prefetch hint (`_mm_prefetch` on x86-64, `prfm pldl1keep` by inline assembly on AArch64), and the other `prfm` addressing forms and hints, to price them |
| `table` | open-addressing hash table (16-byte slots, load 0.5); probe plain, with a look-ahead of `d` keys, and in groups of `g` |
| `tree` | a random binary search tree in an arena (about 30 dependent misses per lookup); plain loop against AMAC state machines with `g` lanes in flight |
| `adaptive` | the distance rule from ClickHouse's `PrefetchingHelper` (read in its source, not run there), computed up front or measured from the first 100 probes while running |

Every variant is checked against single sequential lookups for present and absent keys, the reserved key 0, repeats, empty input, and
distances and lane counts of 0, 1, 2, 3, 7, 16, 64 and larger than the input. Distances, group sizes and lanes are swept from 1 to 256.

## Run it

```sh
cargo run --release -p cb-dbperf-prefetch-interleave     # about 3 minutes
cargo test --release -p cb-dbperf-prefetch-interleave    # 6 checks, a second or two
```

## What one run showed

The x86 tables first; the Apple M4 Pro run follows them.

4 vCPU x86-64 VM, median of 10, 65,536 lookups a batch, half of them absent. Numbers move 10 to 30 percent between runs.

| Workload | Plain | Best variant | Gain |
|---|---|---|---|
| Hash probe, 2 MiB table (in cache) | 13.1 ns | look-ahead d=16: 10.3 | 1.3x |
| Hash probe, 256 MiB table | 29.5 ns | look-ahead d=16: 13.1 | 2.3x |
| Tree of 4 M nodes (64 MiB), about 30 misses a lookup | 795 ns | AMAC 64 lanes: 79 | 10x |

- A plain hash probe at 256 MiB cost 29.5 ns, not the 80 to 100 ns of a miss: the out-of-order core already overlaps three or four
  independent probes. Prefetching adds the rest.
- Look-ahead beat group prefetching here (13.1 against 20.6 ns at 256 MiB). A group waits for its slowest line and then stalls while
  the next group starts; look-ahead keeps a steady stream in flight. Large groups got worse (22.6 ns at g=64).
- AMAC scaled with lanes: 1.0x at 1, 1.7x at 4, 3.5x at 8, 4.2x at 16, 7.5x at 32, 10x at 64. It had not stopped at 64; the number of
  outstanding misses a core can hold (line fill buffers, about 10 to 16 on x86 cores) should cap it, and 64 lanes also help by
  filling the instruction window with independent work. The cap was not reached or located here (no counters).
- **The adaptive rule** (distance = 4 x 100 ns / iteration cost, clamped to 4..32) chose 14 for the big table (best in the sweep: 16)
  and 31 for the small one (best: 16, and 31 cost 3 percent). It is a good starting value, not an optimum.
- **Honest negative:** with a table in cache, prefetching gained 1.3x at best and group prefetching at g=4 was slower than plain
  (13.9 against 13.1 ns). Prefetch costs instructions; it only pays when misses are there to hide.
- The tree built by random insertion is 58 levels deep at 4 million nodes, against 22 if balanced, so the 795 ns plain figure is for a
  poor tree: a real index is shallower. The ratio is what transfers.

## On the MacBook Pro (Apple M4 Pro)

Apple M4 Pro (8 performance and 4 efficiency cores), 24 GB, macOS 27.0, rustc 1.98.1. Median of 3 runs; the machine was not quiet
(another process held one core at 100%, load 4 to 5). Spreads within a row were mostly under 10 percent.

| Workload | Plain | Look-ahead d=8 | d=16 | d=64 | d=256 | Best group | Measured distance |
|---|---|---|---|---|---|---|---|
| Hash probe, 2 MiB table | 5.1 | 4.4 | 4.6 | 5.1 | 5.0 | 4.8 (g=128) | 5.1 |
| Hash probe, 256 MiB table | 6.6 | 4.7 | 5.0 | 5.1 | 5.5 | 5.4 (g=32) | 5.3 |

| Lanes (tree of 4 M nodes) | 1 (plain) | 2 | 4 | 8 | 16 | 32 | 64 | 128 | 256 |
|---|---|---|---|---|---|---|---|---|---|
| ns per lookup | 301 | 175 | 131 | 73 | 48 | 34 | 30.4 | 30.4 | 31.2 |

| `prfm` form, look-ahead d=16, 256 MiB | ns per probe |
|---|---|
| no prefetch (same loop) | 8.1 |
| `pldl1keep [address]` | 5.1 |
| `pldl1keep [base, offset]` | 5.3 |
| `pldl1keep [base, idx, lsl #3]` | 5.2 |
| `pldl1strm [address]` | 5.6 |
| `pldl2keep [address]` | 6.6 |

- A plain probe into 256 MiB costs 6.6 ns here against 29.5 on the VM: this core overlaps many more independent misses by itself, so prefetch buys
  less (1.4 times against 2.3).
- Group prefetching reached its best at 16 to 64 and never caught look-ahead on the large table.
- AMAC gained 10 times and stopped gaining at 64 lanes (the VM's curve was still falling at 64).
- **The measured distance did no better than a fixed 8 or 16.** It chose 32 (the clamp) both times, because the loop is so cheap that 400 ns over
  the cost of an iteration is over 32; the flat floor of the sweep hides the error.
- **ClickHouse's `prfm` trap did not appear.** Its source says the form with the scaled index was slower than no prefetch on a Neoverse V1; on the
  M4 it cost the same as the register form (5.2 against 5.1). `pldl2keep` was clearly worse than `pldl1keep`.
- Loop shape mattered as much as the distance: an earlier build in which the measured-distance loop was a separate copy of the same source, with
  the same distance 32, ran at 3.4 ns on the large table against 4.8 for the fixed loop. The two are now one function, and the reason was not found.

## Not done

Hardware counters (line-fill-buffer occupancy, misses per lookup), prefetching with `_MM_HINT_T1/T2/NTA` on x86, huge pages to remove TLB misses from the picture (see `cb-memory-hierarchy`), batching inside a B-tree with
`cb-dbperf-node-layout`'s static tree, coroutine-style interleaving in the language. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
