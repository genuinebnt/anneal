//! The database: one `RwLock` around the state, the simulated disk with injectable crashes, the write path
//! (validate, log, apply), flush, compaction, checkpoint and recovery.

use std::collections::BTreeMap;
use std::sync::RwLock;

use crate::collection::{Collection, CompactionJob, CompactionPlan, build_compaction};
use crate::config::{Config, Metrics, bump};
use crate::error::{DbError, Result, schema_err};
use crate::filter::Filter;
use crate::query::{Hit, Query};
use crate::schema::{Meta, Record, Schema, is_ident};
use crate::snapshot::{decode_snapshot, encode_snapshot};
use crate::wal::{WalOp, encode_frame, read_wal};

// ============================================================ the database ============================================================
#[derive(Clone, Default)]
pub(crate) struct Disk {
    pub(crate) snapshot: Option<Vec<u8>>,
    pub(crate) wal: Vec<u8>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum CrashPoint {
    /// the next append persists only this many bytes of its frame
    TornAppend(usize),
    /// the next checkpoint replaces the snapshot but dies before truncating the WAL
    AfterSnapshotBeforeTruncate,
}
pub(crate) struct Inner {
    pub(crate) disk: Disk,
    pub(crate) collections: BTreeMap<String, Collection>,
    last_lsn: u64,
    crash: Option<CrashPoint>,
    crashed: bool,
}
impl Inner {
    fn alive(&self) -> Result<()> {
        if self.crashed {
            Err(DbError::Crashed)
        } else {
            Ok(())
        }
    }
    fn coll(&self, name: &str) -> Result<&Collection> {
        self.collections
            .get(name)
            .ok_or_else(|| DbError::NoCollection(name.into()))
    }
    fn coll_mut(&mut self, name: &str) -> Result<&mut Collection> {
        self.collections
            .get_mut(name)
            .ok_or_else(|| DbError::NoCollection(name.into()))
    }
    /// Make `op` durable, then apply it. Callers have already validated it.
    fn log_and_apply(&mut self, op: WalOp, cfg: &Config, m: &Metrics) -> Result<()> {
        let frame = encode_frame(self.last_lsn + 1, &op);
        if let Some(CrashPoint::TornAppend(keep)) = self.crash {
            self.disk
                .wal
                .extend_from_slice(&frame[..keep.min(frame.len() - 1)]);
            self.crashed = true;
            return Err(DbError::Crashed);
        }
        self.disk.wal.extend_from_slice(&frame);
        bump(&m.wal_bytes, frame.len() as u64);
        self.last_lsn += 1;
        self.apply(op, cfg, m)
    }
    /// Shared by the live write path and by recovery.
    fn apply(&mut self, op: WalOp, cfg: &Config, m: &Metrics) -> Result<()> {
        match op {
            WalOp::Create(name, schema) => {
                self.collections.insert(name, Collection::new(schema));
            }
            WalOp::Put(name, id, rec) => {
                let c = self.coll_mut(&name)?;
                if rec.vector.len() != c.schema.dim || c.schema.check_meta(&rec.meta).is_err() {
                    return Err(DbError::Corrupt("logged row violates the schema"));
                }
                c.put(id, rec);
                if c.mem.len() >= cfg.flush_at && c.flush(cfg) {
                    bump(&m.flushes, 1);
                }
            }
            WalOp::Delete(name, id) => {
                self.coll_mut(&name)?.delete(id);
            }
        }
        Ok(())
    }
}

/// The handle shared between threads: every method takes `&self`.
pub struct Db {
    cfg: Config,
    pub(crate) inner: RwLock<Inner>,
    pub(crate) metrics: Metrics,
}
impl Db {
    /// Recovery IS the constructor: snapshot, then WAL records newer than it, then cut off a torn tail.
    pub(crate) fn open(mut disk: Disk, cfg: Config) -> Result<Db> {
        let metrics = Metrics::default();
        let (snap_lsn, collections) = match &disk.snapshot {
            Some(bytes) => decode_snapshot(bytes)?,
            None => (0, BTreeMap::new()),
        };
        let (ops, valid) = read_wal(&disk.wal)?;
        disk.wal.truncate(valid); // new appends must not sit behind garbage
        let mut inner = Inner {
            disk,
            collections,
            last_lsn: snap_lsn,
            crash: None,
            crashed: false,
        };
        for (lsn, op) in ops {
            if lsn <= snap_lsn {
                continue; // already inside the snapshot
            }
            if lsn != inner.last_lsn + 1 {
                return Err(DbError::Corrupt("gap in log sequence numbers"));
            }
            inner.apply(op, &cfg, &metrics)?;
            inner.last_lsn = lsn;
            bump(&metrics.wal_replayed, 1);
        }
        Ok(Db {
            cfg,
            inner: RwLock::new(inner),
            metrics,
        })
    }
    pub fn new(cfg: Config) -> Db {
        Db::open(Disk::default(), cfg).expect("an empty disk always opens")
    }
    fn read<T>(&self, f: impl FnOnce(&Inner) -> Result<T>) -> Result<T> {
        let g = self.inner.read().expect("lock poisoned");
        g.alive()?;
        f(&g)
    }
    fn write<T>(&self, f: impl FnOnce(&mut Inner) -> Result<T>) -> Result<T> {
        let mut g = self.inner.write().expect("lock poisoned");
        g.alive()?;
        f(&mut g)
    }
    pub(crate) fn create_collection(&self, name: &str, schema: Schema) -> Result<()> {
        schema.validate()?;
        if !is_ident(name) {
            return schema_err("collection names are identifiers");
        }
        self.write(|i| {
            if i.collections.contains_key(name) {
                return Err(DbError::CollectionExists(name.into()));
            }
            i.log_and_apply(WalOp::Create(name.into(), schema), &self.cfg, &self.metrics)
        })
    }
    fn store(
        &self,
        name: &str,
        id: u64,
        vector: &[f32],
        meta: Meta,
        must_be_new: bool,
    ) -> Result<()> {
        self.write(|i| {
            let c = i.coll(name)?;
            if must_be_new && c.loc.contains_key(&id) {
                return Err(DbError::DuplicateId(id));
            }
            c.schema.check_meta(&meta)?;
            let rec = Record {
                vector: c.schema.metric.prepare(vector, c.schema.dim)?,
                meta,
            };
            i.log_and_apply(WalOp::Put(name.into(), id, rec), &self.cfg, &self.metrics)?;
            bump(&self.metrics.writes, 1);
            Ok(())
        })?;
        self.maybe_compact(name)
    }
    pub(crate) fn insert(&self, name: &str, id: u64, vector: &[f32], meta: Meta) -> Result<()> {
        self.store(name, id, vector, meta, true)
    }
    pub(crate) fn upsert(&self, name: &str, id: u64, vector: &[f32], meta: Meta) -> Result<()> {
        self.store(name, id, vector, meta, false)
    }
    /// Returns whether the id existed. Deleting a missing id writes nothing.
    pub(crate) fn delete(&self, name: &str, id: u64) -> Result<bool> {
        let existed = self.write(|i| {
            if !i.coll(name)?.loc.contains_key(&id) {
                return Ok(false);
            }
            i.log_and_apply(WalOp::Delete(name.into(), id), &self.cfg, &self.metrics)?;
            bump(&self.metrics.deletes, 1);
            Ok(true)
        })?;
        self.maybe_compact(name)?;
        Ok(existed)
    }
    pub(crate) fn get(&self, name: &str, id: u64) -> Result<Option<Record>> {
        self.read(|i| Ok(i.coll(name)?.get(id)))
    }
    pub(crate) fn search(&self, name: &str, query: &Query) -> Result<Vec<Hit>> {
        self.read(|i| i.coll(name)?.query(query, &self.cfg, &self.metrics))
    }
    pub(crate) fn count(&self, name: &str, filter: Option<&Filter>) -> Result<usize> {
        self.read(|i| i.coll(name)?.count(filter))
    }
    pub(crate) fn flush(&self, name: &str) -> Result<bool> {
        self.write(|i| {
            let did = i.coll_mut(name)?.flush(&self.cfg);
            bump(&self.metrics.flushes, did as u64);
            Ok(did)
        })
    }
    pub(crate) fn plan_compaction(
        &self,
        name: &str,
        force: bool,
    ) -> Result<Option<CompactionPlan>> {
        self.read(|i| {
            let c = i.coll(name)?;
            let inputs = c.pick_compaction(&self.cfg, force);
            Ok((!inputs.is_empty()).then(|| CompactionPlan {
                collection: name.into(),
                schema: c.schema.clone(),
                inputs,
            }))
        })
    }
    pub(crate) fn commit_compaction(&self, job: CompactionJob) -> Result<bool> {
        self.write(|i| {
            let name = job.collection.clone();
            let ok = i.coll_mut(&name)?.commit(job);
            bump(
                if ok {
                    &self.metrics.compactions
                } else {
                    &self.metrics.stale_compactions
                },
                1,
            );
            Ok(ok)
        })
    }
    /// plan -> build -> commit. A real server would run this on a background thread; the steps are the same.
    pub(crate) fn compact(&self, name: &str, force: bool) -> Result<bool> {
        match self.plan_compaction(name, force)? {
            Some(plan) => self.commit_compaction(build_compaction(plan, &self.cfg)),
            None => Ok(false),
        }
    }
    fn maybe_compact(&self, name: &str) -> Result<()> {
        if self.cfg.auto_compact {
            self.compact(name, false)?;
        }
        Ok(())
    }
    pub(crate) fn snapshot_bytes(&self) -> Result<Vec<u8>> {
        self.read(|i| Ok(encode_snapshot(i.last_lsn, &i.collections)))
    }
    pub(crate) fn checkpoint(&self) -> Result<()> {
        self.write(|i| {
            i.disk.snapshot = Some(encode_snapshot(i.last_lsn, &i.collections)); // atomic replace = commit point
            if i.crash == Some(CrashPoint::AfterSnapshotBeforeTruncate) {
                i.crashed = true;
                return Err(DbError::Crashed);
            }
            i.disk.wal.clear();
            bump(&self.metrics.checkpoints, 1);
            Ok(())
        })
    }
    pub(crate) fn restore(snapshot: &[u8], cfg: Config) -> Result<Db> {
        Db::open(
            Disk {
                snapshot: Some(snapshot.to_vec()),
                wal: vec![],
            },
            cfg,
        )
    }
    pub(crate) fn arm_crash(&self, at: CrashPoint) {
        self.inner.write().expect("lock poisoned").crash = Some(at);
    }
    /// What survives a process death: only the disk.
    pub(crate) fn into_disk(self) -> Disk {
        self.inner.into_inner().expect("lock poisoned").disk
    }
}
