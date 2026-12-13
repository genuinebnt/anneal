# cb-dbperf-direct-io

Direct I/O priced on a real file. Crate 9 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md). `O_DIRECT` and its tables are Linux
only; macOS has its own module and tables (below).

| Module | What |
|---|---|
| `buf` | `AlignedBuf` (4 KiB aligned from `std::alloc`, 16 KiB on macOS), a position-only byte pattern so any read can be checked alone, and a block reader that verifies what it read |
| `dio` (Linux) | `open_direct_read` and `open_direct_write` (the Linux `O_DIRECT` and `O_DSYNC` flag values through `custom_flags`, chosen per architecture) |
| `mac` (macOS) | `F_NOCACHE`, `F_BARRIERFSYNC` and plain `fsync`, eviction without root (`msync(MS_INVALIDATE)`) with `mincore` to check it, and `Ring`: POSIX `aio_read` completed through `kqueue` with a chosen number in flight |

Checks on macOS (`tests/macos.rs`, 7): buffered, uncached and `kqueue` reads return the bytes written at 4, 16 and 64 KiB and depths 1, 3 and 32; a misaligned uncached read is **served correctly, not refused**; a read past the end is an error; eviction leaves no page
resident and a read brings all back; `kqueue` calls a file readable before any read; uncached writes, with and without `O_DSYNC`, are visible to a buffered read.

Checks on Linux (`tests/oracle.rs`, 4): aligned buffers are aligned and rounded up; buffered and direct random reads at 4, 16 and 64 KiB return exactly the bytes written;
a read with a misaligned offset, buffer or length is refused with an error (never silently wrong), and the aligned call works; direct writes, with and without `O_DSYNC`, are
read back correctly by an ordinary buffered read. Where the file system refuses `O_DIRECT` (tmpfs does), the tests print a skip message and pass.

## Run it

```sh
cargo run --release -p cb-dbperf-direct-io     # about 30 seconds (60 on macOS), writes a 1 GiB file under the temp directory
cargo test --release -p cb-dbperf-direct-io    # 4 checks on Linux, 7 on macOS
```

## What one run showed

The x86 tables first; the Apple M4 Pro run follows them.

4 vCPU x86-64 cloud VM, ext4 on a virtual disk, run as root so the page cache could be dropped before the cold rows (the run printed that it worked). Queue depth here is the
number of threads each holding one blocking `pread`, since `io_uring` needs `libc` or raw syscalls and this crate is std only. A virtual disk is not the owner's SSD.

| Random 4 KiB reads, 1 GiB file | reads/s | p50 us | p99 us |
|---|---|---|---|
| buffered, cold, 1 thread | 25,124 | 37 | 68 |
| buffered, warm, 1 thread | 1,231,116 | 0.7 | 1.3 |
| buffered, warm, 4 threads | 3,670,190 | 1.0 | 1.5 |
| direct, depth 1 | 25,215 | 39 | 64 |
| direct, depth 2 | 48,212 | 39 | 68 |
| direct, depth 4 | 69,388 | 52 | 143 |
| direct, depth 16 | 66,967 | 238 | 344 |
| direct, depth 32 | 70,815 | 442 | 606 |

| Direct random reads, 8 threads | reads/s | MB/s |
|---|---|---|
| 4 KiB | 63,949 | 262 |
| 16 KiB | 76,933 | 1,260 |
| 64 KiB | 42,696 | 2,798 |
| 256 KiB | 12,822 | 3,361 |

| Sequential read of 1 GiB | GB/s |
|---|---|
| buffered, cold, 1 MiB reads (kernel readahead) | 3.64 |
| buffered, warm | 10.25 |
| direct, 1 thread, 4 KiB / 64 KiB / 1 MiB / 8 MiB | 0.11 / 1.19 / 4.86 / 6.06 |
| direct, 2 / 4 threads, 1 MiB | 3.17 / 3.00 |

| Durable 64 KiB write, median / p99 us | |
|---|---|
| buffered write + fdatasync | 59 / 125 |
| O_DIRECT, no sync | 65 / 152 |
| O_DIRECT + fdatasync | 94 / 121 |
| O_DIRECT, O_DSYNC | 94 / 123 |

- Bypassing the cache made no single read faster: a cold buffered 4 KiB read and a direct one both took about 38 us (25,000 a second). Direct I/O does not speed up reads. It
  removes the double buffering, the kernel copy and the cache pollution, and it hands the database control of what stays in memory. A warm page-cache hit was 50 times faster than any
  device read, which is the buffer pool's job to match.
- Throughput rose with depth until about 4 outstanding reads (25,000, then 48,000, then 69,000 a second) and then stopped near 70,000, while latency kept rising with the queue
  (p50 52 us at depth 4, 442 us at depth 32). Past the knee, depth buys only latency. The knee is this virtual device's, and has to be re-found on each device.
- A 4 KiB sequential read through `O_DIRECT` ran at 0.11 GB/s, 55 times slower than 1 MiB reads at 4.9 GB/s: each call pays a syscall, and nothing reads ahead. Large aligned reads are
  the rule for scans. An 8 MiB read reached 6.1 GB/s, above cold buffered reads (3.6 GB/s, kernel readahead).
- **Honest negative:** splitting the scan across 2 or 4 threads was slower than one thread at 1 MiB (3.2 and 3.0 against 4.9 GB/s). The cause was not found; contention on a 4-vCPU VM or
  the virtual device's request handling are guesses. A scan is not made faster by threads by default.
- Writes: `O_DIRECT | O_DSYNC` and `O_DIRECT` plus `fdatasync` cost the same (94 us), and a buffered write plus `fdatasync` was a little cheaper (59 us) on this device. The device,
  not the path, set the price. Whether `O_DIRECT` writes bypass the drive's cache is a property of the device and the file system, not of the flag.

## On the MacBook Pro (Apple M4 Pro, internal SSD)

Apple M4 Pro, 24 GB, macOS 27.0, rustc 1.98.1, APFS. Median of 3 runs, 1 s a row; the machine was not quiet (another process held one core at
100%). macOS has neither `O_DIRECT` nor `io_uring`, so every `io_uring` rung of this crate's plan is **Linux only**.

What stands in for them, and how it differs:

- `F_NOCACHE` is a hint about caching, not a contract about the path: a misaligned read is served where `O_DIRECT` refuses it, and a file that is
  already cached is still read from memory (1 us below).
- `kqueue` cannot say when a file read has finished: `EVFILT_READ` on a file means "not at the end", and reported all 1,073,741,824 bytes ready
  before a single read. Completion works through POSIX `aio_read` with `SIGEV_KEVENT`, which is what `Ring` does. The kernel collects the
  request when it delivers the event, so the result must be read from `kevent64`'s extension words; `aio_return` afterwards fails.
- `purge` needs root; `msync(MS_INVALIDATE)` evicts one file without it, checked with `mincore`.

| Random reads, 1 GiB file | 4 KiB: reads/s | p50 / p99 us | 16 KiB: reads/s | p50 / p99 us |
|---|---|---|---|---|
| buffered, cold, 1 thread | 10,162 | 104 / 156 | 10,279 | 104 / 148 |
| buffered, warm, 1 thread | 1,214,632 | 0.8 / 1.2 | 776,956 | 1.3 / 1.6 |
| `F_NOCACHE`, file still cached | 932,963 | 1.0 / 1.4 | 688,412 | 1.4 / 1.8 |
| `F_NOCACHE`, 1 thread | 13,010 | 76 / 104 | 9,364 | 104 / 148 |
| `F_NOCACHE`, 8 threads | 100,074 | 78 / 129 | 70,428 | 107 / 205 |
| `F_NOCACHE`, 32 threads | 137,082 | 148 / 2,032 | 182,484 | 156 / 410 |
| `kqueue` + aio, depth 1 | 12,216 | 80 / 123 | 9,035 | 109 / 156 |
| `kqueue` + aio, depth 8 | 91,491 | 86 / 139 | 66,684 | 113 / 213 |
| `kqueue` + aio, depth 32 | 166,609 | 188 / 295 | 118,116 | 262 / 426 |

| `F_NOCACHE`, 8 threads, by block | 4 KiB | 16 KiB | 64 KiB | 256 KiB |
|---|---|---|---|---|
| MB/s | 413 | 1,159 | 2,389 | 5,367 |

| Sequential read of 1 GiB, GB/s | |
|---|---|
| buffered, cold / warm, 1 MiB reads | 6.6 / 21 |
| `F_NOCACHE`, 1 thread, 4 KiB / 16 KiB / 64 KiB / 1 MiB / 8 MiB | 0.19 / 0.46 / 0.52 / 3.1 / 5.8 |
| `F_NOCACHE`, 2 / 4 threads, 1 MiB | 5.1 / 6.5 |

| Durable 64 KiB write, median / p99 us | | durable |
|---|---|---|
| buffered + `fsync` | 30 / 43 | no |
| buffered + `F_BARRIERFSYNC` | 426 / 2,753 | no |
| buffered + `F_FULLFSYNC` | 4,063 / 4,850 | yes |
| `F_NOCACHE` alone / with `O_DSYNC` | 51 / 117 and 43 / 90 | no |
| `F_NOCACHE` + `F_FULLFSYNC` | 4,063 / 4,981 | yes |

- A `kqueue` ring on one thread matches threads up to depth 8 and passes them at 4 KiB, depth 32 (167,000 against 137,000 reads/s); at 16 KiB it
  stops at 118,000 where 32 threads reach 182,000. `kern.aiothreads` is 4 on this machine; whether that is the limit was not tested. The 32-thread figure is the least stable: one of the
  three runs did 14,000 reads/s.
- Unlike on the VM, **threads make a sequential scan faster** (3.1 to 6.5 GB/s from 1 to 4), and an uncached single thread with small reads is
  far below the drive: nothing reads ahead for it.
- `O_DSYNC` on macOS is not durability: it costs what a plain write costs.

## Not done

`io_uring` (registered buffers, SQ polling, fixed files: needs raw syscalls or `libc`), `posix_fadvise` and `madvise` readahead hints, `readahead` against explicit prefetch, `dispatch_io` on macOS
(the `kqueue` path was built instead), and huge pages. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
