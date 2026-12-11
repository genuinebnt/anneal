# cb-io-amortization

Input and output, where the cost is the number of times a program crosses into the kernel. Four modules, Linux only.

- `syscalls`: the toll of one system call, then 1,000,000 records written and read back in five and three ways. A wrapper counts
  the calls that reach the file, so the count is exact; `strace -c` agrees (see below).
- `copy`: a 256 MiB file moved with a read and write loop at three buffer sizes, with `sendfile`, and with `std::io::copy`.
- `reactor`: an echo server on one thread with `epoll` against a thread per connection, with the events returned by each wait counted.
- `uring`: an `io_uring` written against the kernel's structures: setup, the three `mmap`s, submission, completion, with `NOP`
  and `READ`. Checked against `pread`.

## Run it

```sh
cargo run --release -p cb-io-amortization                    # six tables, about 90 seconds
cargo test --release -p cb-io-amortization                   # 11 checks, about 1 second
cargo run --release -p cb-io-amortization --example count per   # then: strace -f -c -e trace=write,writev <the binary> per
```

## What the run shows

One x86-64 cloud VM, kernel 6.18, 4 vCPUs, files in the page cache. Best of three.

| Question | Result |
|---|---|
| One `getppid()` system call | 65 ns; `Instant::now()` with no call 21 ns |
| 1,000,000 16-byte records, one `write` each | 1,000,000 calls, 197 ns each to a file, 74 to `/dev/null` |
| The same with `BufWriter` 8 KiB, 64 KiB | 1,954 and 245 calls; 15.3 and 11.4 ns |
| `write_vectored`, 64 records a call | 15,625 calls; 29 ns (slower than buffering: it builds 64 slices per call) |
| One `write` of everything | 1 call; 7.4 ns, which includes assembling the 16 MB |
| Reading back: per record, `BufReader` 64 KiB, `read_to_end` | 1,000,001, 246 and 21 calls; 157, 18 and 19 ns |
| Copying 256 MiB: 4 KiB, 64 KiB, 1 MiB buffers | 131,073, 8,193 and 513 calls; 1.72, 1.52 and 1.57 GB/s |
| `sendfile` and `io::copy` | 2 calls and 0 counted; 1.67 and 1.69 GB/s: no gain here |
| Echo, 128 connections | epoll 3.4 µs per message, threads 11.8 µs; 9.6 events per `epoll_wait` |
| Echo, 1 connection | 29 µs both: a round trip is two thread wake-ups |
| `io_uring` no-op, batch 1, 8, 64, 256 | 158, 29, 18, 21 ns each; 400,000 to 1,563 `enter` calls |
| `io_uring` 4 KiB cached reads, batch 1 and 256, against `pread` | 1,310 and 1,013 ns against 1,195 |

## Mistakes the first versions made

- `read_to_end` was expected to take a handful of calls. It takes 21 for 16 MB because the buffer grows and each growth probes
  with another read. The test now bounds it, and the table shows 21.
- I expected `sendfile` to win the copy table. It did not on this machine: every variant is bounded near 1.6 GB/s by the cost of
  allocating the destination's page-cache pages, not by the copy through user space. The table reports that and does not hide it.
- `strace -c` counts one more `write` than the wrapper: the `println!` that reports the count. The wrapper and `strace` agree exactly otherwise.

## What was not run

- macOS `kqueue`, Windows IOCP and Windows `io_uring`-like registered I/O. The `epoll` and `io_uring` code is Linux only.
- No direct-I/O (`O_DIRECT`), registered buffers, or submission-queue polling. The ring uses `io_uring_enter` for every batch.
- No networking over a real NIC. The echo test is loopback, so it measures the kernel's TCP path and the wake-ups, not the wire.
- The sandbox allowed `io_uring_setup`. Some container runtimes block it; the tests skip when it fails.
