# Guided source reads: Postgres, RocksDB, DuckDB, SQLite, TiKV

Interviewers for database roles ask "have you read X's code?" The honest answer is easiest when you have traced exactly one write
and one query through it. Each section below gives one of each as a numbered path of `file: function`, what to notice at each
step, and the cookbook recipe that builds the same idea small, so you can read the real code with a model in your head.

## Read this first: what is verified and what is not

I wrote these paths **from memory**. The environment that built them could read only this repository, not Postgres, RocksDB,
DuckDB, SQLite or TiKV, so I could not open one file to confirm a name. Treat every path and function below as **unverified**.
Names in these projects are stable at the level of files and well-known functions, but they do move.

Run `python3 tools/check-source-guides.py` on a machine where `gh` can read public repositories. It fetches every file named
here and checks that each function appears in it, and prints `MISSING` or `PARTIAL` for what is wrong. Fix those lines
before you rely on the guide. A line marked **(?)** is one I am less sure of than the rest.

Where I know the idea but not the function, I name the idea and no function.

How to read: open the file, search for the function, read it with the "notice" line in mind, and stop. You are tracing a path,
not reading a codebase. Budget one hour per path.

---

## PostgreSQL

Recipes that match: `cb-disk-btree-on-buffer-pool` (4100, pages, buffer pool, latch crabbing), `cb-ssi-serializable-snapshot-isolation`
(4101, snapshots and SSI), `cb-mini-kv-store` (the WAL).

### One write: `INSERT INTO t VALUES (...)`

1. `src/backend/tcop/postgres.c`: `PostgresMain` and `exec_simple_query`. Notice: the whole life of a simple query is one function:
   parse, analyse, plan, then run in a portal.
2. `src/backend/executor/nodeModifyTable.c`: `ExecModifyTable`, `ExecInsert`. Notice: an INSERT is a plan node like any other.
3. `src/backend/access/heap/heapam.c`: `heap_insert`. Notice: the tuple gets `xmin` = the inserting transaction id, and no `xmax`.
   That pair is the whole MVCC visibility story (4101).
4. `src/backend/access/transam/xloginsert.c`: `XLogRegisterBuffer`, `XLogInsert`. Notice: the change is described to the log
   before the page is marked dirty, and the record carries the page's LSN.
5. `src/backend/access/nbtree/nbtinsert.c`: `_bt_doinsert`, `_bt_split`. Notice: one index insert per index, each with its own
   WAL record; compare the split with 4100's.
6. `src/backend/access/transam/xact.c`: `CommitTransaction`, `RecordTransactionCommit`; `src/backend/access/transam/xlog.c`: `XLogFlush`.
   Notice: the commit is durable when the commit record is flushed, not when any data page is written. This is write-ahead logging.

### One query: `SELECT ... FROM a JOIN b ... WHERE ...`

1. `src/backend/tcop/postgres.c`: `exec_simple_query` again, this time the planning step.
2. `src/backend/optimizer/plan/planner.c`: `standard_planner`, `subquery_planner`, `grouping_planner`.
3. `src/backend/optimizer/path/allpaths.c`: `make_one_rel`, `set_rel_pathlist`. Notice: every relation gets candidate access paths with costs.
4. `src/backend/optimizer/path/joinrels.c`: `join_search_one_level` (**?**). Notice: dynamic programming over subsets of relations, as in the
   Selinger recipes.
5. `src/backend/executor/execMain.c`: `standard_ExecutorRun`, `ExecutePlan`. Notice: pull model, one tuple per call down the tree.
6. `src/backend/executor/nodeHashjoin.c`: `ExecHashJoin`. Notice: the build and probe phases are a state machine in one function.
7. `src/backend/access/heap/heapam_visibility.c`: `HeapTupleSatisfiesMVCC`; `src/backend/utils/time/snapmgr.c`: `GetTransactionSnapshot`.
   Notice: visibility is decided per tuple by comparing `xmin` and `xmax` with the snapshot.

---

## RocksDB

Recipes that match: `cb-mini-kv-store` (memtable, WAL, SSTables, compaction), the LSM and bloom recipes in the database chapter.

### One write: `db->Put(key, value)`

1. `db/db_impl/db_impl_write.cc`: `DBImpl::WriteImpl`. Notice: `Put` becomes a `WriteBatch` and goes through one entry point.
2. `db/write_thread.cc`: `WriteThread::JoinBatchGroup`, `EnterAsBatchGroupLeader`. Notice: group commit. The first writer to arrive
   becomes the leader and writes everyone's batch with one WAL append and one fsync.
3. `db/log_writer.cc`: `Writer::AddRecord`. Notice: the log is cut into fixed-size blocks and a record may span them; each fragment has a CRC.
4. `db/write_batch.cc`: `WriteBatchInternal::InsertInto`; `db/memtable.cc`: `MemTable::Add`. Notice: the memtable is a skip list
   keyed by user key, then sequence number, so newer versions sort first.
5. `db/db_impl/db_impl_compaction_flush.cc`: flush a full memtable to an SST (`DBImpl::FlushMemTableToOutputFile`).
6. `table/block_based/block_based_table_builder.cc`: `Add`, `Finish`. Notice: data blocks, index block, filter block, footer.
7. `db/compaction/compaction_job.cc`: `CompactionJob::Run`; `db/version_set.cc`: `VersionSet::LogAndApply`. Notice: the set of live
   files is itself a log (the MANIFEST), updated atomically when a compaction finishes.

### One read: `db->Get(key)`

1. `db/db_impl/db_impl.cc`: `DBImpl::GetImpl`. Notice: it first takes a reference to a consistent "super version".
2. `db/memtable.cc`: `MemTable::Get`, then immutable memtables.
3. `db/version_set.cc`: `Version::Get`. Notice: level 0 files can overlap, so all are checked newest first; deeper levels are
   sorted and non-overlapping, so one file per level is picked by binary search.
4. `table/block_based/block_based_table_reader.cc`: `BlockBasedTable::Get`. Notice: the bloom filter is consulted before any data block is read.

---

## DuckDB

Recipes that match: `cb-parquet-arrow-format` (4103, columnar layout, row groups, statistics, dictionary, pushdown), the vectorised
execution and morsel-parallelism recipes.

### One query: `SELECT sum(x) FROM t WHERE y > 5`

1. `src/main/client_context.cpp`: `ClientContext::Query`, `PendingQueryInternal`. Notice: one entry for every API.
2. `src/planner/binder.cpp`: `Binder::Bind`. Notice: names and types are resolved here, producing a logical plan.
3. `src/optimizer/optimizer.cpp`: `Optimizer::Optimize`. Notice: a fixed list of rewrite passes (filter pushdown, join order, and others).
4. `src/execution/physical_plan_generator.cpp`: turns the logical plan into physical operators.
5. `src/parallel/pipeline.cpp`, `src/parallel/pipeline_executor.cpp`: `PipelineExecutor::Execute`. Notice: the plan is cut into
   pipelines at the operators that must see all input (a hash join build, an aggregate). Each pipeline runs on many threads, each
   taking a chunk of rows at a time.
6. `src/storage/table/row_group.cpp`, `src/storage/table/column_data.cpp`: scanning. Notice: a row group keeps min/max per column
   segment, so `y > 5` can skip a whole group (the same idea as the pushdown in 4103). Data moves in vectors of about 2048 values.
7. `src/execution/operator/join/physical_hash_join.cpp`: `PhysicalHashJoin` build and probe sinks and sources.

### One write: `INSERT`, then `CHECKPOINT`

1. `src/transaction/duck_transaction.cpp`: how a transaction records its changes (local storage) until commit.
2. `src/storage/write_ahead_log.cpp`: `WriteAheadLog`. Notice: DuckDB logs its changes, then folds the log into the main file at a checkpoint.
3. `src/storage/checkpoint_manager.cpp`: `SingleFileCheckpointWriter`. Notice: this is where each column segment picks a compression
   (constant, RLE, dictionary, bit packing; see `src/storage/compression/`).

---

## SQLite

Recipes that match: `cb-disk-btree-on-buffer-pool` (4100), `cb-crash-consistency-fault-fs` (4102, rollback journal and WAL protocols
are in `protocols.rs`).

### One write: `INSERT INTO t VALUES (...)`

1. `src/parse.y` and `src/insert.c`: `sqlite3Insert`. Notice: SQLite does not run a plan tree; it compiles SQL into bytecode for a
   virtual machine. Run `EXPLAIN INSERT ...` in the shell and read the program.
2. `src/vdbe.c`: `sqlite3VdbeExec`, the `OP_Transaction` and `OP_Insert` cases. Notice: one huge switch; each case is a few lines.
3. `src/btree.c`: `sqlite3BtreeInsert`, `balance_nonroot`. Notice: the table is a B+tree keyed by rowid; indexes are separate B-trees.
4. `src/pager.c`: `sqlite3PagerCommitPhaseOne`. Notice: the pager owns durability. In rollback-journal mode the original pages are
   saved first and the journal is synced before the database file is changed.
5. `src/wal.c`: `sqlite3WalFrames`, `sqlite3WalCheckpoint`, `sqlite3WalFindFrame`. Notice: in WAL mode a commit appends frames
   and a reader looks a page up in the WAL index first. Compare with the protocols in 4102.

### One query

1. `src/prepare.c`: `sqlite3Prepare`; `src/select.c`: `sqlite3Select`; `src/where.c`: `sqlite3WhereBegin`, `whereLoopAddBtree`.
   Notice: the planner is a cost-based search over "loops" (a table with an index choice) and is small enough to read in one sitting.
2. Then `EXPLAIN QUERY PLAN` and `EXPLAIN` in the shell, side by side with the code.

---

## TiKV

Recipes that match: `cb-raft-membership-snapshots-multiraft` (4104; this section is the real version of that crate) and the Percolator
and MVCC transaction recipes.

### One write: `kv_prewrite` then `kv_commit` (a Percolator transaction)

1. `src/server/service/kv.rs`: `kv_prewrite`. Notice: gRPC handler that hands the request to the storage layer.
2. `src/storage/mod.rs`: `Storage::prewrite`; `src/storage/txn/actions/prewrite.rs`: `prewrite`. Notice: it checks for a conflicting
   lock or a newer write, then writes a lock.
3. `components/txn_types/src/lock.rs`: `Lock`. Notice: the primary key, the start timestamp and a TTL are in the lock.
4. The write command becomes a Raft command: `components/raftstore/src/store/peer.rs`: `propose` and
   `components/raftstore/src/store/fsm/peer.rs`: `propose_raft_command`. Notice: nothing is written to the store until the
   region's Raft group has committed the entry.
5. `components/raftstore/src/store/fsm/apply.rs`: `handle_raft_entry_normal`. Notice: committed entries are applied on a separate thread pool from the one that does Raft I/O.
6. `src/storage/txn/actions/commit.rs`: `commit`. Notice: commit replaces the lock with a write record.

### One reconfiguration: split a region

1. `components/raftstore/src/store/worker/split_check.rs`: `handle_split_check`. Notice: a background worker decides a region is too big.
2. The split is proposed as an admin command through the region's Raft log; `components/raftstore/src/store/fsm/apply.rs`: `exec_batch_split`.
   Notice: the split happens at one log position on every replica, the same design as `Payload::Split` in 4104.
3. `components/raftstore/src/store/fsm/peer.rs`: `on_ready_split_region`: the new region's peers are created. Notice: a replica that
   missed this receives the new region through a snapshot (`components/raftstore/src/store/snap.rs`), as in 4104's tests.
4. `apply.rs`: `exec_change_peer` is the membership change (joint consensus is supported in the Raft library TiKV uses).

---

## How to use this in an interview

For each system keep three sentences ready: what the write path does before it acknowledges, what the read path checks before it
returns, and one thing the code does that surprised you. The surprise is the proof you read it. Good candidates: group commit in
RocksDB's write thread, SQLite compiling to bytecode, Postgres deciding visibility per tuple, DuckDB cutting plans into pipelines at
the operators that need all their input, TiKV applying committed entries on a separate pool from the one that does Raft I/O.
