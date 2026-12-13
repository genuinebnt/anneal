# cb-dbperf-lsm-tuning

An in-memory LSM tree built to be tuned. Crate 11 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `bloom` | Bloom filter with double hashing; 0 bits per key means no filter |
| `memtable` | two memtables behind one trait: an ordered map and an append log with a hash index that sorts at flush |
| `lsm` | the tree: sorted tables of blocks with an index and a filter, leveled or tiered compaction, an optional value log with a separation threshold, and compaction as a resumable job that runs to the end at once (inline) or advances a few entries per put (incremental). Counters for blocks and bytes read, bytes written, filter rejects and false positives, and stalls |

Checks (`tests/oracle.rs`, 6): every one of 36 configurations (leveled 4 and 10, tiered 3; inline and two slice sizes; with and without separation; 0 and 10 filter bits, with tiny tables to reach many levels) equals a
`BTreeMap` for every key, present and absent, both while compactions are still running and after they finish; leveled ends with at most one run per level and tiered with fewer than T; tiered writes less and holds more runs than leveled on one workload; separation cuts tree writes by more than 10 times for 1 KiB values;
the Bloom filter has no false negatives and a false positive rate within twice the theory at 4, 8, 10 and 14 bits; both memtables return the same sorted newest values.

Not a storage engine: tables live in memory, so the "reads" are counted blocks and bytes and the nanoseconds are CPU only. No device latency is measured here.

## Run it

```sh
cargo run --release -p cb-dbperf-lsm-tuning     # about 35 seconds
cargo test --release -p cb-dbperf-lsm-tuning    # 6 checks
```

## What one run showed

4 vCPU x86-64 VM. The counters (blocks, bytes, write and space amplification) are exact and repeat. The nanosecond columns moved by 10 to 40 percent between runs; read them for order, not for the second digit.

| Bloom bits per key (1 M keys, tiered 4, 4 runs) | 0 | 2 | 5 | 10 | 16 |
|---|---|---|---|---|---|
| filter size, MiB | 0 | 0.32 | 0.80 | 1.60 | 2.56 |
| absent key: blocks read per lookup | 4.00 | 1.45 | 0.30 | 0.02 | 0.00 |
| absent key: ns | 1,017 | 669 | 324 | 224 | 221 |
| present key: blocks per lookup | 3.45 | 1.78 | 0.99 | 0.79 | 0.77 |

| Block size (leveled 10, present keys) | 512 | 1 KiB | 4 KiB | 16 KiB | 64 KiB |
|---|---|---|---|---|---|
| index, KiB | 973 | 487 | 122 | 30 | 8 |
| bytes read per get | 397 | 793 | 3,173 | 12,691 | 50,748 |

| Policy, 2 M puts over 1 M keys | write amp | space amp | runs | present: blocks/get | absent: ns |
|---|---|---|---|---|---|
| leveled, T = 4 | 4.05 | 1.22 | 2 | 0.84 | 228 |
| leveled, T = 10 | 5.94 | 1.44 | 2 | 0.83 | 248 |
| tiered, T = 4 | 2.11 | 1.67 | 5 | 0.85 | 360 |
| tiered, T = 10 | 1.44 | 1.82 | 11 | 0.88 | 487 |

| Put latency, 1.5 M puts, 1 MiB memtable | p50 us | p99 | p99.9 | p99.99 | max |
|---|---|---|---|---|---|
| inline compaction | 0.12 | 0.33 | 0.6 | 78 | 193,306 |
| incremental, 16 entries per put | 0.19 | 2.56 | 32 | 737 | 151,994 (3 stalls) |
| incremental, 64 | 0.13 | 7.17 | 32 | 688 | 44,056 |
| incremental, 256 | 0.13 | 18.94 | 39 | 557 | 42,440 |
| incremental, 1024 | 0.12 | 0.46 | 100 | 508 | 40,959 |

| Memtable, ns per op | put | get | sorted drain (per entry) |
|---|---|---|---|
| ordered map | 137 | 111 | 15 |
| hash index + log | 62 | 18 | 211 |

| Value separation (leveled 10) | tree write amp | total write amp | tree size, MiB |
|---|---|---|---|
| 128 B, inline / separated | 6.62 / 0.17 | 6.62 / 1.12 | 22.5 / 1.9 |
| 1 KiB, inline / separated | 13.18 / 0.02 | 13.18 / 1.02 | 102 / 1.9 |
| 4 KiB, inline / separated | 13.98 / 0.01 | 13.98 / 1.00 | 430 / 1.9 |

- Filter bits: 10 bits per key cut the blocks read for an absent key from 4.0 to 0.02 and the lookup from about 1,000 to 220 ns; 16 bits bought almost nothing more. At 5 bits the lookup still read 0.30 blocks. The measured false-positive count matched the theory for 4 runs of 10 bits (0.023 a lookup, theory about 0.03).
- Block size traded index size against bytes read: from 512 B to 64 KiB the index fell 120 times and the bytes read per get rose 128 times. In memory the CPU time barely moved (690 to 920 ns), so **the best block size cannot be read from this run**: it depends on device latency and bandwidth, which are not here.
- Leveled against tiered is the usual trade, measured: tiered 4 wrote half as much (2.1 against 4.1), and held 5 runs against 2, so an absent-key lookup cost 360 ns against 228 and space was 1.67 times the data against 1.22. Tiered 10 wrote the least (1.4) and read the most (11 runs, 487 ns).
- **Honest negative on stalls:** spreading compaction over puts did not remove the worst case. The p99 got worse (0.33 us inline against 2.6 to 19 us sliced), the p99.99 got much worse (78 us against 500 to 740), and the maximum stayed at 41 to 44 ms against 193 ms inline. A 40 ms floor remained even with no write stall counted. The cause was not measured; freeing the large replaced tables when a job installs is the first suspect. A sliced compaction trades a rare long pause for frequent short ones, and slice sizes set where the p99 lands.
- The hash-and-log memtable put and got 2 to 6 times faster than the ordered map, and paid for it at flush: a sort of 211 ns an entry against 15. Whether that is a win depends on how many reads the memtable serves before it flushes.
- Separating values moved the write cost out of the tree: for 1 KiB values the tree write amplification fell from 13.2 to 0.02, and the total (tree plus value log) from 13.2 to 1.02. The cost is a second read per lookup (a pointer, then the value), which in memory showed as 0 to 20 percent and on a real device is one more I/O. There is no value-log garbage collection here, so overwritten values are never reclaimed: space is not measured and would grow.

## Not done

Real files and a device, a skip list or concurrent memtable, partial (per-file) compaction, level sizing by `max_bytes_for_level_multiplier` dynamics, Monkey-style per-level filter allocation,
range scans, deletes and tombstones, value-log garbage collection, compression, and the M4. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md). The plan's older LSM crates are `cb-lsm-compaction-strategies`, `cb-wisckey-kv-separation` and `cb-mini-kv-store`.
