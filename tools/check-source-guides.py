#!/usr/bin/env python3
"""Check that every file and symbol named in docs/cookbook/SOURCE_READING_GUIDES.md exists in the real repository.

Run it where `gh` can read public repositories:  python3 tools/check-source-guides.py
It prints OK / PARTIAL / MISSING per file. The guide was written from memory (the build container could not read these
repositories), so run this first and fix any line it flags before trusting the guide.
"""
import subprocess
L = {
"postgres/postgres": [
 ("src/backend/tcop/postgres.c", ["exec_simple_query", "PostgresMain", "pg_plan_queries"]),
 ("src/backend/parser/gram.y", ["stmtmulti", "InsertStmt"]),
 ("src/backend/optimizer/plan/planner.c", ["standard_planner", "subquery_planner", "grouping_planner"]),
 ("src/backend/optimizer/path/allpaths.c", ["make_one_rel", "set_rel_pathlist"]),
 ("src/backend/optimizer/path/joinrels.c", ["make_rel_from_joinlist", "join_search_one_level"]),
 ("src/backend/executor/execMain.c", ["standard_ExecutorRun", "ExecutePlan"]),
 ("src/backend/executor/nodeModifyTable.c", ["ExecInsert", "ExecModifyTable"]),
 ("src/backend/executor/nodeHashjoin.c", ["ExecHashJoin"]),
 ("src/backend/access/heap/heapam.c", ["heap_insert", "heap_page_prune_and_freeze"]),
 ("src/backend/access/heap/heapam_visibility.c", ["HeapTupleSatisfiesMVCC"]),
 ("src/backend/access/nbtree/nbtsearch.c", ["_bt_search", "_bt_binsrch"]),
 ("src/backend/access/nbtree/nbtinsert.c", ["_bt_doinsert", "_bt_split"]),
 ("src/backend/access/transam/xloginsert.c", ["XLogInsert", "XLogRegisterBuffer"]),
 ("src/backend/access/transam/xlog.c", ["XLogFlush", "XLogInsertRecord", "CreateCheckPoint"]),
 ("src/backend/access/transam/xact.c", ["CommitTransaction", "RecordTransactionCommit"]),
 ("src/backend/access/transam/xlogrecovery.c", ["PerformWalRecovery"]),
 ("src/backend/storage/buffer/bufmgr.c", ["ReadBuffer_common", "StrategyGetBuffer", "FlushBuffer"]),
 ("src/backend/storage/buffer/freelist.c", ["StrategyGetBuffer"]),
 ("src/backend/utils/time/snapmgr.c", ["GetTransactionSnapshot"]),
 ("src/backend/storage/ipc/procarray.c", ["GetSnapshotData"]),
 ("src/backend/commands/vacuum.c", ["vacuum"]),
 ("src/backend/access/heap/vacuumlazy.c", ["heap_vacuum_rel"]),
],
"facebook/rocksdb": [
 ("db/db_impl/db_impl_write.cc", ["DBImpl::WriteImpl", "DBImpl::WriteToWAL", "DBImpl::PreprocessWrite"]),
 ("db/write_thread.cc", ["WriteThread::JoinBatchGroup", "WriteThread::EnterAsBatchGroupLeader"]),
 ("db/write_batch.cc", ["WriteBatchInternal::InsertInto", "WriteBatch::Put"]),
 ("db/memtable.cc", ["MemTable::Add", "MemTable::Get"]),
 ("db/log_writer.cc", ["Writer::AddRecord", "Writer::EmitPhysicalRecord"]),
 ("db/db_impl/db_impl.cc", ["DBImpl::GetImpl", "DBImpl::Open"]),
 ("db/version_set.cc", ["VersionSet::LogAndApply", "Version::Get"]),
 ("db/db_impl/db_impl_compaction_flush.cc", ["DBImpl::FlushMemTableToOutputFile", "DBImpl::BackgroundCompaction"]),
 ("db/compaction/compaction_job.cc", ["CompactionJob::Run", "CompactionJob::ProcessKeyValueCompaction"]),
 ("db/compaction/compaction_picker_level.cc", ["LevelCompactionBuilder", "PickCompaction"]),
 ("table/block_based/block_based_table_builder.cc", ["BlockBasedTableBuilder::Add", "BlockBasedTableBuilder::Finish"]),
 ("table/block_based/block_based_table_reader.cc", ["BlockBasedTable::Get", "BlockBasedTable::Open"]),
 ("db/db_impl/db_impl_open.cc", ["DBImpl::Recover", "DBImpl::RecoverLogFiles"]),
],
"duckdb/duckdb": [
 ("src/main/client_context.cpp", ["ClientContext::Query", "ClientContext::PendingQueryInternal"]),
 ("src/planner/binder.cpp", ["Binder::Bind"]),
 ("src/optimizer/optimizer.cpp", ["Optimizer::Optimize"]),
 ("src/execution/physical_plan_generator.cpp", ["PhysicalPlanGenerator::"]),
 ("src/parallel/pipeline.cpp", ["Pipeline::"]),
 ("src/parallel/pipeline_executor.cpp", ["PipelineExecutor::Execute"]),
 ("src/parallel/executor.cpp", ["Executor::"]),
 ("src/execution/operator/join/physical_hash_join.cpp", ["PhysicalHashJoin::"]),
 ("src/storage/table/row_group.cpp", ["RowGroup::"]),
 ("src/storage/table/column_data.cpp", ["ColumnData::"]),
 ("src/storage/write_ahead_log.cpp", ["WriteAheadLog::"]),
 ("src/storage/compression/rle.cpp", ["RLE"]),
 ("src/storage/compression/bitpacking.cpp", ["BitpackingState"]),
 ("src/transaction/duck_transaction.cpp", ["DuckTransaction::"]),
 ("src/storage/checkpoint_manager.cpp", ["SingleFileCheckpointWriter"]),
],
"sqlite/sqlite": [
 ("src/btree.c", ["sqlite3BtreeInsert", "sqlite3BtreeBeginTrans", "balance_nonroot"]),
 ("src/pager.c", ["sqlite3PagerCommitPhaseOne", "sqlite3PagerGet", "pager_write"]),
 ("src/wal.c", ["sqlite3WalFrames", "sqlite3WalCheckpoint", "sqlite3WalFindFrame"]),
 ("src/vdbe.c", ["sqlite3VdbeExec", "OP_Insert", "OP_Transaction"]),
 ("src/select.c", ["sqlite3Select"]),
 ("src/where.c", ["sqlite3WhereBegin", "whereLoopAddBtree"]),
 ("src/insert.c", ["sqlite3Insert"]),
 ("src/prepare.c", ["sqlite3Prepare"]),
 ("src/build.c", ["sqlite3StartTable"]),
],
"tikv/tikv": [
 ("components/raftstore/src/store/fsm/peer.rs", ["fn propose_raft_command", "fn on_ready_split_region", "fn on_raft_message"]),
 ("components/raftstore/src/store/peer.rs", ["fn propose", "fn handle_raft_ready_append", "fn propose_normal"]),
 ("components/raftstore/src/store/fsm/apply.rs", ["fn exec_batch_split", "fn handle_raft_entry_normal", "fn exec_change_peer"]),
 ("components/raftstore/src/store/worker/split_check.rs", ["fn handle_split_check"]),
 ("components/raftstore/src/store/snap.rs", ["Snapshot"]),
 ("src/storage/txn/actions/prewrite.rs", ["fn prewrite"]),
 ("src/storage/txn/actions/commit.rs", ["fn commit"]),
 ("src/storage/mvcc/reader/reader.rs", ["fn get_write"]),
 ("src/storage/mod.rs", ["fn prewrite", "fn get"]),
 ("components/txn_types/src/lock.rs", ["struct Lock"]),
 ("src/server/service/kv.rs", ["fn kv_prewrite", "fn kv_get"]),
],
}

bad = 0
for repo, files in L.items():
    for path, syms in files:
        r = subprocess.run(["gh", "api", f"repos/{repo}/contents/{path}", "-H", "Accept: application/vnd.github.raw"], capture_output=True, text=True)
        if r.returncode != 0:
            print("MISSING", repo, path, r.stderr.strip()[:80]); bad += 1; continue
        miss = [s for s in syms if s not in r.stdout]
        print("OK     " if not miss else "PARTIAL", repo, path, ("missing: %s" % miss) if miss else "")
        bad += bool(miss)
raise SystemExit(1 if bad else 0)
