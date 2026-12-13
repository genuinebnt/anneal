# cb-dbperf-direct-io

Direct I/O priced on a real file. Crate 9 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md). Linux only.

| Module | What |
|---|---|
| `dio` | `AlignedBuf` (4 KiB aligned from `std::alloc`), `open_direct_read` and `open_direct_write` (the Linux `O_DIRECT` and `O_DSYNC` flag values through `custom_flags`, chosen per architecture), a position-only byte pattern so any read can be checked alone, and a block reader that verifies what it read |

Checks (`tests/oracle.rs`, 4): aligned buffers are aligned and rounded up; buffered and direct random reads at 4, 16 and 64 KiB return exactly the bytes written;
a read with a misaligned offset, buffer or length is refused with an error (never silently wrong), and the aligned call works; direct writes, with and without `O_DSYNC`, are
read back correctly by an ordinary buffered read. Where the file system refuses `O_DIRECT` (tmpfs does), the tests print a skip message and pass.

## Run it

```sh
cargo run --release -p cb-dbperf-direct-io     # about 30 seconds, writes a 1 GiB file under the temp directory
cargo test --release -p cb-dbperf-direct-io    # 4 checks
```

## What one run showed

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

## Not done

`io_uring` (registered buffers, SQ polling, fixed files: needs raw syscalls or `libc`), `posix_fadvise` and `madvise` readahead hints, `readahead` against explicit prefetch, `F_NOCACHE` and
`F_FULLFSYNC` on macOS, 16 KiB logical pages on Apple Silicon, huge pages, and the M4. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
