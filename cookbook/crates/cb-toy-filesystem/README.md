# cb-toy-filesystem

A toy UNIX filesystem stored in one file. The file is treated as an array of 4096-byte blocks, and everything above
that is ordinary Rust: a buffer cache, a write-ahead journal, bitmaps, inodes, directories and paths.

This was once a single 3,100-line example file. It is now a crate, with one module for each layer, so you can read
one layer at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
the on-disk layout, how the journal commits, what fsck checks and what the crash tests cannot prove.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-toy-filesystem   # run every check and print what each one covered
cargo test --release -p cb-toy-filesystem  # the same checks, one test each, plus unit tests
```

## Reading order

Read from the bottom of the stack up. The first six files form a chain: each one uses only the files above it in
this table.

| File | Layer |
|---|---|
| `src/errors.rs` | `FsError`, the one error type. |
| `src/block.rs` | The 4096-byte block, little-endian fields and CRC-32. |
| `src/device.rs` | The `BlockDevice` trait, a device in a real file and one in memory. |
| `src/fault.rs` | A device that crashes on purpose: lost, torn and reordered writes. |
| `src/cache.rs` | The buffer cache: LRU, write-back, dirty blocks are never evicted. |
| `src/layout.rs` | What the bytes on disk mean: the superblock, the inode, the geometry. |
| `src/fs.rs` | The `Fs` handle, `format` and `mount`. |
| `src/journal.rs` | Transactions, the commit protocol and recovery. |
| `src/alloc.rs` | The bitmaps (a next-fit allocator) and the inode table. |
| `src/bmap.rs` | Which disk block holds a file's n-th block: direct, indirect, double indirect. |
| `src/dir.rs` | Directories of 64-byte entries, and path resolution. |
| `src/ops.rs` | The public operations: `create`, `write`, `rename` and the rest. |
| `src/fsck.rs` | The consistency check and its repairs. |

`Fs` is one struct, and its methods are spread over the last seven files, one `impl` block each. That is why its
fields are `pub(crate)`: every one of those files works on them. The methods call each other freely. For example,
`format` in `fs.rs` opens a transaction from `journal.rs` and makes the root directory with `dir.rs`. Read them in
the order above, and each one mostly calls methods you have already seen.

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/model.rs` | The reference model: a map from path to node. |
| `src/checks/generate.rs` | Seeded random operations, paths and contents. |
| `src/checks/random.rs` | The model test and the crash test, and the summary numbers. |
| `src/checks/features.rs` | Hand-written checks, the size limits and a full device. |
| `src/checks/disk.rs` | fsck on planted damage, garbage images and a real file. |
| `src/checks/regressions.rs` | Fourteen bugs that once got through, one check each. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the project and see every check pass, with counts like "3876 crash points".
So the binary has to run the checks, and the tests have to run the same ones. Both can only reach the library, so
`src/checks/` lives there and both call it. The checks need the internals (they plant damage in a bitmap, or read
the cache's hit count), and inside the crate they can reach them.

## What is public

The public API is the filesystem as a user sees it:

- `Fs` with `format`, `mount`, `into_device` and the operations (`create`, `mkdir`, `write`, `read`, `truncate`,
  `unlink`, `rmdir`, `link`, `rename`, `stat`, `readdir`, `dump`, `fsck`, `free_blocks`).
- The devices: the `BlockDevice` trait, `MemDisk` and `FileDevice`.
- `Geometry`, `FsError`, `Stat`, `Kind`, `Node`, `FsckReport`, `Clock`, and the size constants the demo prints.
- `checks`, for the binary and the tests.

Everything else is `pub(crate)` or private: the cache, the journal format, the inode and the superblock never leave
the crate.
