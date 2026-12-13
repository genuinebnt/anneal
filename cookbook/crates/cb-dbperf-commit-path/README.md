# cb-dbperf-commit-path

The commit path priced on a real file. Crate 4 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `record` | `[len][crc][lsn][payload]` records, three checksum options, and `scan`, which stops at the first torn, corrupt or missing record |
| `crc` | CRC-32 (IEEE), byte at a time and slicing-by-8 |
| `log` | a log file with two strategies: `SyncEach` (write and `fdatasync` under one lock) and `Group` (leader and followers on a condvar, with an optional window the leader waits before it takes the queue); optional preallocation |

Checks (`tests/oracle.rs`, 6): CRC equals the standard check value `0xCBF43926` and the two versions agree for 200 lengths, also when computed in two parts;
`scan` returns every record and cuts exactly at the last record for every torn length; a flipped bit in the length field or the last byte cuts the log at that
record; a zero-filled tail is not a record; with 4 or 8 writer threads both strategies leave every commit in the file with contiguous LSNs, each thread's commits in order,
no duplicates, and an acked record is already readable in the file when `commit` returns; group commit with a 500 us window shares syncs; a preallocated log scans to the same records.

These tests read the file through the page cache. They prove the ordering and the format, not that bytes survived a power cut: that needs a fault-injecting
file system (`cb-crash-consistency-fault-fs`) or a real power pull.

## Run it

```sh
cargo run --release -p cb-dbperf-commit-path     # about 40 seconds (80 on macOS), writes under the temp directory
cargo test --release -p cb-dbperf-commit-path    # 7 checks
```

## What one run showed

The x86 tables first; the Apple M4 Pro run follows them.

4 vCPU x86-64 cloud VM, ext4 on a virtual disk. **This disk's sync is fast (25 to 150 us), far from a consumer SSD's flush (hundreds of us to ms) and
nothing like a spinning disk, so it probably does not flush a device cache on every call.** The numbers show the shape of each trade-off and not the owner's
hardware. The M4 run in [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md) is the real price. Timings moved 10 to 40 percent between runs.

The figures come from a histogram with coarse buckets at this size, which is why the 4 ms medians are identical.

| Write then sync, median / p99 us | no sync | fdatasync | fsync |
|---|---|---|---|
| 512 B, append | 0.2 / 2.1 | 48 / 197 | 48 / 121 |
| 512 B, preallocated | 0.3 / 0.7 | 26 / 68 | 25 / 51 |
| 4 KiB, append | 1.2 / 4.0 | 98 / 176 | 100 / 148 |
| 4 KiB, preallocated | 1.0 / 1.6 | 28 / 57 | 29 / 64 |
| 64 KiB, append | 10 / 42 | 148 / 238 | 143 / 180 |
| 64 KiB, preallocated | 12 / 55 | 63 / 109 | 57 / 147 |

| 128 B commits | threads | commits/s | p50 us | p99 us | commits per sync |
|---|---|---|---|---|---|
| sync each | 1 / 16 / 64 | 19,984 / 18,365 / 16,877 | 50 / 54 / 59 | 94 / 106 / 125 | 1.0 |
| group, no wait | 1 | 22,256 | 47 | 90 | 1.0 |
| group, no wait | 16 | 42,536 | 344 | 1,049 | 4.3 |
| group, 100 us | 16 | 41,279 | 369 | 754 | 14.5 |
| group, 1 ms | 16 | 12,511 | 1,311 | 1,769 | 16.0 |
| group, 1 ms | 64 | 38,208 | 1,704 | 2,425 | 63.8 |

| Window at 16 threads | 0 | 50 us | 200 us | 1 ms | 4 ms |
|---|---|---|---|---|---|
| commits/s | 40,818 | 39,560 | 36,156 | 12,578 | 3,707 |
| p99 us | 1,081 | 836 | 672 | 1,606 | 4,981 |

| Parallel log files, 16 threads | 1 | 2 | 4 |
|---|---|---|---|
| commits/s | 42,476 | 72,294 | 88,266 |
| p99 us | 1,081 | 483 | 500 |

| Encode one record | none | CRC bytewise | CRC slice-by-8 |
|---|---|---|---|
| 128 B | 4 ns | 245 ns (0.52 GB/s) | 55 ns (2.34 GB/s) |
| 8 KiB | 51 ns | 16,983 ns (0.48 GB/s) | 4,325 ns (1.89 GB/s) |

- A preallocated file made a 4 KiB sync 3.5 times cheaper (28 against 98 us) because `fdatasync` has no size change to record. Zero-filling the log once at creation is cheap insurance.
- Group commit more than doubled throughput at 16 threads (42,500 against 18,400 commits per second) for 4.3 commits per sync, but a single thread gained nothing: group commit needs concurrent committers.
- **Honest negative: a window did not pay here.** When a sync costs 30 to 100 us, a leader that sleeps 100 us (the real sleep was about 170 us) doubles single-thread latency (221 against 47 us p50) for no throughput. It only pays with many writers (64 threads, 1 ms: 63.8 commits per sync) or an expensive sync. The right window is a fraction of the sync cost, which must be measured on the target disk.
- Latency and throughput pulled apart: at 16 threads the no-wait leader had p50 344 us against 54 for sync-each. Each commit waits for the batch ahead of it. Throughput rose, individual latency rose with it.
- Splitting one log into 2 and 4 files raised throughput to 72,000 and 88,000 and halved p99 here. On a device that serializes flushes it will not; this VM's disk overlaps them. Not verified on real hardware.
- CRC-32 one byte at a time ran at 0.5 GB/s, 4.4 times slower than slicing-by-8 (2.3 GB/s): 16,983 against 4,325 ns for an 8 KiB record. At 128 bytes the checksum is 55 ns of a 20 us commit, so it is not what limits the commit rate, but a byte-at-a-time CRC on a large-record path is. Hardware CRC (`crc32` on AArch64, `pclmulqdq` on x86) was not tried.

## On the MacBook Pro (Apple M4 Pro, internal SSD)

Apple M4 Pro, 24 GB, macOS 27.0, rustc 1.98.1, APFS on the internal drive. Median of 3 runs; the machine was not quiet (another process
held one core at 100%).

On Apple targets Rust's `File::sync_data` and `sync_all` both call `fcntl(F_FULLFSYNC)`, so the log here is durable as written. The crate's
`Sync` enum adds the calls that are not.

| Write then sync, median / p99 us | no sync | `fsync` | `fdatasync` | `F_BARRIERFSYNC` | `F_FULLFSYNC` |
|---|---|---|---|---|---|
| 512 B, append | 1.3 / 6.7 | 24 / 42 | 23 / 38 | 125 / 737 | 4,063 / 4,981 |
| 512 B, preallocated | 6.4 / 20 | 49 / 109 | 34 / 54 | 129 / 623 | 4,063 / 5,112 |
| 4 KiB, preallocated | 9.2 / 42 | 49 / 156 | 49 / 197 | 164 / 688 | 4,063 / 5,112 |
| 64 KiB, preallocated | 17 / 164 | 41 / 52 | 33 / 47 | 117 / 508 | 4,063 / 5,112 |

| 128 B commits, `F_FULLFSYNC` | threads | commits/s | p50 us | p99 us | commits per sync |
|---|---|---|---|---|---|
| sync each | 1 / 16 / 64 | 248 / 248 / 243 | 4,063 | 5,243 / 1,567,166 / 1,744,830 | 1.0 |
| group, no wait | 16 / 64 | 2,064 / 7,607 | 8,126 | 9,961 / 11,010 | 8.5 / 32 |
| group, 100 us | 16 / 64 | 3,823 / 13,858 | 4,063 / 4,325 | 5,767 / 9,175 | 16 / 62 |
| group, 1 ms | 16 / 64 | 2,851 / 11,166 | 5,636 / 5,898 | 7,340 / 7,995 | 16 / 64 |

| Window at 16 threads | 0 | 50 us | 200 us | 1 ms | 4 ms |
|---|---|---|---|---|---|
| `F_FULLFSYNC`, commits/s | 2,053 | 3,794 | 3,416 | 2,783 | 1,761 |
| plain `fsync` (not durable), commits/s | 198,253 | 147,743 | 43,173 | 11,273 | 3,181 |

| Parallel log files, 16 threads | 1 | 2 | 4 |
|---|---|---|---|
| `F_FULLFSYNC`, commits/s | 2,077 | 1,188 | 1,022 |
| plain `fsync`, commits/s | 198,146 | 214,320 | 154,031 |

With plain `fsync` the same tables read 47,875 commits/s for one thread (22 us), 318,731 for 64 threads with a 100 us window.

- **`fsync` returns 80 to 170 times sooner than `F_FULLFSYNC` and does not make the data durable.** A benchmark that calls `fsync` on a Mac is
  measuring the drive's cache. `fdatasync` behaves like `fsync`; `F_BARRIERFSYNC` (order only) sits between.
- A durable commit costs 4 ms, so one committer gets 248 a second. Group commit reaches 13,858 with 64 (56 times).
- **The group window pays here**, the reverse of the x86 result: 50 us of waiting nearly doubles the rate at 16 threads, because a sync is 4 ms and
  the window is 1% of it.
- **Splitting the log makes it slower** (2,077 commits/s for one file, 1,022 for four): the drive serializes full flushes, as the x86 run guessed it
  might.
- **Sync per commit has tails of seconds** under threads (p99 1.6 s at 16): the mutex is held across a 4 ms flush and is not fair, so some threads
  wait hundreds of flushes. Group commit does not have this, and it is a reason of its own to use it.
- Append and preallocated cost the same under `F_FULLFSYNC`: the flush dwarfs the size update that made preallocation 3.5 times cheaper on the VM.
- CRC: slice-by-8 2.3 to 3.1 GB/s, bytewise 0.53 to 0.64.

## Not done

`O_DIRECT` and `O_DSYNC` (crate 9), power-loss testing, pipelined commit (ack on a flushed LSN while the next batch fills),
a ring-buffer log with padded insert slots (see the PostgreSQL notes in the plan), compression, and a fair lock for sync-per-commit (see the M4 tails below). See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
