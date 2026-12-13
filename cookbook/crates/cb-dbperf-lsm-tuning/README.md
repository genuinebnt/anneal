# cb-dbperf-lsm-tuning

An LSM tree built to be tuned, with tables in memory or in files. Crate 11 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `bloom` | Bloom filter with double hashing; 0 bits per key means no filter |
| `disk` | table files: blocks written as the merge produces them, synced before use, read with `pread` (`F_NOCACHE` on macOS), deleted when the last reference goes |
| `memtable` | two memtables behind one trait: an ordered map and an append log with a hash index that sorts at flush |
| `lsm` | the tree: sorted tables of blocks with an index and a filter, leveled or tiered compaction, an optional value log with a separation threshold, and compaction as a resumable job that runs to the end at once (inline) or advances a few entries per put (incremental). Counters for blocks and bytes read, bytes written, filter rejects and false positives, and stalls |

Checks (`tests/oracle.rs`, 7; the seventh runs the configurations with tables in files and checks that exactly one file per live table remains): every one of 36 configurations (leveled 4 and 10, tiered 3; inline and two slice sizes; with and without separation; 0 and 10 filter bits, with tiny tables to reach many levels) equals a
`BTreeMap` for every key, present and absent, both while compactions are still running and after they finish; leveled ends with at most one run per level and tiered with fewer than T; tiered writes less and holds more runs than leveled on one workload; separation cuts tree writes by more than 10 times for 1 KiB values;
the Bloom filter has no false negatives and a false positive rate within twice the theory at 4, 8, 10 and 14 bits; both memtables return the same sorted newest values.

Not a storage engine. By default tables live in memory, so the "reads" are counted blocks and bytes and the nanoseconds are CPU only. With `-- disk` the tables are
files, but the memtable and the value log stay in memory and nothing is recovered from the files (no manifest, no log).

## Run it

```sh
cargo run --release -p cb-dbperf-lsm-tuning             # about 35 seconds, tables in memory
cargo run --release -p cb-dbperf-lsm-tuning -- disk     # about 2 minutes, tables in files under the temp directory
cargo test --release -p cb-dbperf-lsm-tuning            # 7 checks
```

## What one run showed

The x86 tables first; the Apple M4 Pro run follows them.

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

## On the MacBook Pro (Apple M4 Pro, internal SSD)

Apple M4 Pro, 24 GB, macOS 27.0, rustc 1.98.1. Median of 3 runs; the machine was not quiet (another process held one core at 100%). The
counters (blocks, bytes, write amplification) are the same as on x86.

**Tables in memory** (CPU only): absent key with 0 / 10 bits 346 / 123 ns; present key by block size 288 ns (512 B) to 375 ns (64 KiB); leveled 4
against tiered 4, absent key 100 against 152 ns; put latency inline p99.99 2 us and max 53 ms, sliced 16 to 1,024 max 10 to 32 ms.

**Tables in files, reads and writes uncached** (`-- disk`), microseconds:

| Bloom bits per key | 0 | 2 | 5 | 10 | 16 |
|---|---|---|---|---|---|
| absent key: p50 / p99 | 492 / 590 | 135 / 483 | 0.2 / 254 | 0.1 / 121 | 0.1 / 0.4 |
| present key: p50 / p99 | 426 / 590 | 221 / 508 | 119 / 328 | 115 / 229 | 117 / 152 |

| Block size (leveled 10) | 512 B | 1 KiB | 4 KiB | 16 KiB | 64 KiB | 256 KiB |
|---|---|---|---|---|---|---|
| get p50 / p99 | 113 / 160 | 111 / 160 | 115 / 176 | 135 / 262 | 197 / 328 | 270 / 606 |
| index, KiB | 973 | 487 | 122 | 30 | 8 | 2 |
| load 1.5 M puts, s | 21.4 | 10.7 | 3.5 | 2.2 | 2.4 | 1.6 |

| Policy, 2 M puts over 1 M keys | load, s | write amp | present p50 / p99 | absent p99 |
|---|---|---|---|---|
| leveled, T = 4 | 3.6 | 4.05 | 119 / 156 | 0.7 |
| leveled, T = 10 | 4.9 | 5.94 | 117 / 160 | 117 |
| tiered, T = 4 | 4.5 | 2.11 | 119 / 234 | 123 |
| tiered, T = 10 | 2.9 | 1.44 | 119 / 270 | 148 |

| Puts and a get every 50 puts | put p99 / p99.9 / max | get p50 / p99 / p99.9 | get with no writes |
|---|---|---|---|
| inline compaction | 0.2 / 0.3 / 376,076 | 115 / 234 / 483 | 121 / 242 / 557 |
| slice 64 | 32 / 119 / 7,665 | 115 / 229 / 573 | 121 / 229 / 360 |
| slice 1,024 | 0.3 / 434 / 8,260 | 115 / 217 / 492 | 121 / 238 / 508 |

- **The block size can now be read**: 4 to 16 KiB. Smaller blocks do not read faster on this drive (a read costs about 110 us whatever its size) and
  make the load several times slower (21 s against 3.5 s), most likely because compaction reads one block per call with no readahead. Larger blocks cost 70 to 135% on
  the get.
- With a device read at 115 us, one more bit of Bloom filter is worth far more than in memory: 10 bits instead of 0 turns a 492 us absent lookup into
  0.1 us at the median.
- **Slicing compaction removes the long pause here**: the worst put fell from 376 ms to 8 ms. On the VM it did not (a 40 ms floor stayed).
- **The expected effect on read tails did not appear.** Gets taken while compaction was running had the same p50 and p99 as gets on a quiet tree. The
  gets ran between puts on one thread, never while the drive was taking a table write, and the data set is under 200 MB; a drive under concurrent
  load or near full, where its garbage collection works, was not produced.

## Not done

A manifest and recovery for the table files, readahead for compaction, reads concurrent with compaction, a skip list or concurrent memtable, partial (per-file) compaction, level sizing by `max_bytes_for_level_multiplier` dynamics, Monkey-style per-level filter allocation,
range scans, deletes and tombstones, value-log garbage collection, compression. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md). The plan's older LSM crates are `cb-lsm-compaction-strategies`, `cb-wisckey-kv-separation` and `cb-mini-kv-store`.
