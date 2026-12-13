# cb-crash-consistency-fault-fs

A tester that answers one question about any program that writes files: *if the power fails at this exact moment, is every
state the disk could be in one that my recovery code handles?* It takes a trace of the program's system calls, builds every
state a crash is allowed to leave, runs the program's real recovery on each, and reports the states where recovery is wrong.
It is the method of ALICE (Pillai et al., OSDI 2014), small enough to read in an afternoon.

The cookbook's own storage code is the test subject. Run against the LSM store and the disk B+tree, it found three real bugs.
They are fixed in this change and described below, because reading how each was found is the quickest way to learn the model.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-crash-consistency-fault-fs    # every protocol under two models, then the real systems under strace
cargo test --release -p cb-crash-consistency-fault-fs
```

The real-system tests need `strace` and permission to trace; without them they print `SKIPPED` and pass.

## Why testing this is hard

A write is not a promise. `write` returns when the bytes are in the kernel's cache. The disk then holds some of them, in any
order, until a crash or an `fsync` settles it. The promises are small:

| You called | After it returns, a crash cannot lose | It does not promise |
|---|---|---|
| `fsync(file)` | that file's data and size so far | that the file's *name* exists |
| `fsync(directory)` | the creates, renames and unlinks in that directory so far | anything about file contents |
| nothing | nothing | not even that two writes land in the order you made them |

A program that forgets one call works for years, because crashes are rare and the filesystem usually behaves. Then a power cut
leaves a zero-length config file, or a database whose log file has disappeared. Pulling the plug in a lab rarely finds it,
since the bad state needs one unsynced write to be lost while its neighbour survives. This tool does not wait for luck: it
constructs those states.

## How it works, in one worked example

The program replaces a file by writing a temporary file and renaming it over the original, with no `fsync`:

```text
 0  create  config.tmp
 1  write   config.tmp  "config version two ..."   (42 bytes)
 2  rename  config.tmp -> config
 3  marker  ACK
```

*Durable* operations are those a completed sync covers: none here. Everything is *submitted*. Under the `Strict` model, a
crash after operation 2 may keep any subset of {0, 1, 2}. Eight states; one is the bug:

```text
 persisted {0, 2}     config.tmp was created, never written; the rename moved the empty file over `config`.
                      config is now 0 bytes. The old version is gone. The program had not even acknowledged yet.
```

The tester writes that state into a directory, calls the program's recovery check, and the check reports
`config holds 0 bytes that are no version ever written`. Under `Ordered` (only prefixes of the trace may persist) that state
cannot happen, which is why this bug survives on many machines and then ships. Add `fsync(config.tmp)` before the rename and
operation 1 becomes durable before 2 can: the empty-file state is gone. The file is now whole or old, but a crash can still
lose the rename, so an acknowledged update can vanish. Add `fsync(directory)` after the rename and the acknowledgement is
honest. `tests/protocols.rs` runs each of those four steps and asserts the exact result.

Every report has two halves, and keeping them apart is the point:

- **Inconsistent**: recovery failed, or produced a state no prefix of the program's history explains. A bug in any system.
- **Lost acknowledged work**: recovery is correct, but the program had already told a client the operation was done. A bug only if
  the program promised durability. The LSM store here documents that it does not sync its log, so for it this is a measurement,
  and the test asserts it is non-zero.

## Reading order

| File | What it holds |
|---|---|
| `src/trace.rs` | The vocabulary (`Create`, `Write`, `Truncate`, `Rename`, `Unlink`, `Fsync`, `FsyncDir`, `Marker`) and `Recorder`, which builds a trace from a tiny filesystem API. Files are inodes, names point at them. |
| `src/explore.rs` | Durability coverage, the two models, write tearing at sector boundaries, subset enumeration or sampling, de-duplication of identical states, and the `Report`. |
| `src/strace.rs` | Parses `strace -xx` output into a trace, tracking file descriptors, offsets, sizes and renames. A write to descriptor 1 becomes a marker. |
| `src/protocols.rs` | Four ways to replace a file and three to append to a log, with the recovery check for each. |
| `src/workloads.rs` | The LSM store and the B+tree as workloads, with models of "the state after k operations". |
| `tests/protocols.rs` | One test per protocol: the bug it has, or the proof it has none. |
| `tests/real.rs` | The real systems, under strace, at several sector sizes and under both models. |

## What the tester found in this cookbook

**1. The B+tree's log file could vanish.** `FileStorage::open` created `wal.log` and `pages.db` and never synced the directory.
Every record in the log was synced, yet a crash could lose the *name* `wal.log`. Recovery then found no log, while page writes
made earlier (legal, because each had its record synced) survived: the tree was corrupt, not merely behind. Found in the first
run (`page 9 reached from the root has kind 0`). Fix: `fsync` the directory after creating the files.

**2. A torn page was trusted.** With 64-byte sectors, a 256-byte page can reach the disk as new header plus old body. Redo
skipped a page whose LSN was not older than the record's, so it trusted that new header. Fix: redo whole-page images
unconditionally unless a newer record's image is already there. `tests/crash.rs` in the B+tree crate scribbles over every
page body and checks that recovery repairs each.

**3. The LSM store could revive an old value.** After a flush the log is truncated, then new frames are appended from offset
zero. The truncation was never synced. If the truncate was lost but a later frame survived, the new frame overwrote the start of
the *old* log, and replay applied an old frame, a stale put over newer table data. The result matched no prefix of the writes.
Fix: `fsync` after the truncate.

## Asides

- **Why `ext4` hides these bugs.** The mount option `data=ordered` and the rename heuristic ("replace via rename" flushes the
  data first) make the unsafe patterns work on most Linux machines. After ext4 stopped trusting that in 2009, many programs
  lost data overnight. The `Ordered` model is that world; `Strict` is the one you are promised.
- **`fsync` can fail, and then it lies.** After a failed `fsync`, Linux marks the pages clean and the next `fsync` succeeds. A
  database that retries loses data silently. PostgreSQL treats a failed `fsync` as fatal since 2018 ("fsyncgate").
- **Sectors.** Disks promise atomic writes of one sector (512 bytes or 4 KiB), not of your 8 KiB database page. The `sector`
  setting splits writes accordingly. Sector size 1 is the harshest test: every byte persists on its own.
- **Why checksums and zero-length checks matter.** A crash can leave a file extended with zeros. A length of 0 and a CRC of 0
  agree on empty input, so a log reader that trusts the CRC reads a zero tail as a valid empty record. The LSM store has a line for
  exactly this.
- **What is not modelled.** Hardware that lies about flushing, `O_DIRECT`, `mmap` writes, `fdatasync` skipping metadata,
  subdirectories, hard links and extended attributes. Each is a feature to add; none changes the method.

## Try it yourself (break it, then predict)

1. In `protocols.rs`, delete the `r.fsync(t)` from `SyncThenRename`. Before running, say which test fails and which crash state
   the report will show. Run it.
2. Change `Config::sector` to 1 for `SyncBoth`. It still passes. Why? (The log's frames carry a CRC; recovery keeps a valid prefix.)
3. Write a `Recorder` program for "append a record, then update a count in a header at offset 0" with one `fsync` at the end.
   Predict the inconsistent state, then write the `check` function that finds it. Fix it with a second `fsync` and a log.
4. Make `SyncBoth` write its log *before* creating it durable (`fsync_dir` after the appends). Which half of the report changes?

## Interview questions this answers

- *What does `rename` guarantee?* Atomic replacement of the name for concurrent observers. After a crash, only an `fsync` of the
  directory guarantees the new name; only an `fsync` of the file guarantees its contents were there first.
- *Why `fsync` the directory?* A directory is a file whose contents are names. Creating, renaming or deleting changes it, and it
  has its own durability.
- *How does SQLite/LMDB/Postgres avoid torn writes?* SQLite journals old pages; LMDB never overwrites a live page and flips a
  meta page; Postgres logs a full page image the first time a page changes after a checkpoint. All three answer "what if this
  page write is half done".
- *How would you test a storage engine for crash safety?* Record the syscalls, enumerate legal post-crash states, and run recovery on
  each, as here. Add fault injection (`EIO`, `ENOSPC`) for the error paths.

## Limits

One flat directory. Operations by one process in one thread. Crash states are generated from `fsync` coverage and subset
enumeration, not from a model of one filesystem's journal, so a state may be legal under POSIX yet impossible on a given ext4 or
XFS (the check is conservative, and `Ordered` shows the other end). With many unsynced operations the explorer samples, so
absence of a failure there is evidence, not proof.
