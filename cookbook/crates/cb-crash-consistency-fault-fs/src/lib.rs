//! RECIPE 4102 (database): a crash-consistency tester (ALICE style): syscall traces to every legal post-crash disk state, with recovery checked on each.
//! LEVEL: advanced
//! Use in: finding durability bugs in storage engines, WALs, package managers and editors; the "what if the power fails here" interview.   Run: cargo run --release -p cb-crash-consistency-fault-fs
//!
//! WHAT: a program that writes files believes its writes happen in the order it made them. They do not. The OS caches them,
//! the disk reorders them, and a power cut keeps an arbitrary part. Only `fsync` on a file (its data) and `fsync` on the
//! directory (its names) are promises. A crash-consistency bug is a program whose recovery is wrong for some state the disk
//! was allowed to be in, and testing for one by actually pulling the plug finds almost nothing, because the bad states are
//! rare. This crate enumerates them instead (Pillai et al., "All File Systems Are Not Created Equal", OSDI 2014 (ALICE)):
//!
//! 1. TRACE the program's system calls: by hand with `Recorder`, or from a real program with `strace -xx` (`strace.rs`).
//! 2. For every crash point (a crash before operation i), compute the DURABLE operations (covered by a completed fsync) and
//!    the SUBMITTED ones (not covered), and enumerate which of the submitted ones reached the disk (`explore.rs`): any subset
//!    under the `Strict` model (large writes also tear at sector boundaries), or only prefixes under `Ordered`.
//! 3. MATERIALISE each state as a directory, run the program's recovery on it, and check the result.
//!
//! The checks always come in two halves. CONSISTENCY: recovery works and yields a state some prefix of the program's history
//! explains. DURABILITY: it has everything the program ACKNOWLEDGED. A program may promise only the first (a log it never syncs
//! cannot promise the second), and the report keeps the two apart.
//!
//! * `protocols.rs`: four ways to replace a file and three to append to a log, buggy to correct, so you can see which
//!   operation's absence each bug needs.
//! * `workloads.rs`: the real systems in this cookbook, run through the same machinery: the LSM store `cb-mini-kv-store` and
//!   the disk B+tree `cb-disk-btree-on-buffer-pool`. The tester found real bugs in the second; the README says which.
//!
//! COMMON USES: the method behind ALICE, CrashMonkey, Jepsen's filesystem tests, SQLite's crash tests, and the "fsync the
//! directory" lore of PostgreSQL, RocksDB and LMDB. Every database team has this bug in its history.
//! Read: https://www.usenix.org/conference/osdi14/technical-sessions/presentation/pillai (ALICE),
//! https://danluu.com/file-consistency/ (what filesystems guarantee) and https://wiki.postgresql.org/wiki/Fsync_Errors

// Reading order: trace, explore, strace, protocols, workloads.
pub mod explore; // crash points, durability, state enumeration
pub mod protocols; // buggy and fixed file replacement and logging
pub mod strace; // strace log to trace
pub mod trace; // operations and the recorder
pub mod workloads; // the LSM store and the B+tree under test

pub use explore::{Config, Failure, Model, Report, Verdict, explore};
pub use trace::{Op, Recorder, Trace};
