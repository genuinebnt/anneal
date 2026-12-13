# cb-dbperf-prefetch-interleave

Hiding memory latency in lookups. Crate 2 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `prefetch` | one portable prefetch hint: `_mm_prefetch` on x86-64, `prfm pldl1keep` by inline assembly on AArch64 (compiled for `aarch64-unknown-linux-gnu`, never run) |
| `table` | open-addressing hash table (16-byte slots, load 0.5); probe plain, with a look-ahead of `d` keys, and in groups of `g` |
| `tree` | a random binary search tree in an arena (about 30 dependent misses per lookup); plain loop against AMAC state machines with `g` lanes in flight |
| `adaptive` | the distance rule from ClickHouse's `PrefetchingHelper` (read in its source, not run there) |

Every variant is checked against single sequential lookups for present and absent keys, the reserved key 0, repeats, empty input, and
distances and lane counts of 0, 1, 2, 3, 7, 16, 64 and larger than the input.

## Run it

```sh
cargo run --release -p cb-dbperf-prefetch-interleave     # about 90 seconds
cargo test --release -p cb-dbperf-prefetch-interleave    # 6 checks, a second or two
```

## What one run showed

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

## Not done

Hardware counters (line-fill-buffer occupancy, misses per lookup), AArch64 timings (the M4 has a different miss latency and a
different count of outstanding misses; ClickHouse's note about `prfm` forms is to be checked there), prefetching with
`_MM_HINT_T1/T2/NTA`, huge pages to remove TLB misses from the picture (see `cb-memory-hierarchy`), batching inside a B-tree with
`cb-dbperf-node-layout`'s static tree, coroutine-style interleaving in the language. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
