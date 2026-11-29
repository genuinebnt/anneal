//! Stage 11, the append-only log. Loading it on start (a torn tail is cut off, other damage refuses to start),
//! appending each batch's records with the chosen fsync policy, and the background jobs: SAVE, BGSAVE and
//! BGREWRITEAOF. If a write or sync of the log fails, nothing more is acknowledged.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

use crate::config::{Fsync, IoOp};
use crate::engine::{Aof, Bg, Engine, Msg, Out, R, Stats, fr, up};
use crate::protocol::{B, Frame, Limits, encode_cmd, parse_command};
use crate::snapshot::{
    rdb_decode, rdb_encode, snapshot_of, snapshot_to_aof, sync_dir, write_atomic,
};

impl Engine {
    pub(crate) fn load_persistence(&mut self) -> io::Result<()> {
        let mut loaded = false;
        if let Some((p, _)) = self.cfg.aof.clone()
            && p.exists()
            && fs::metadata(&p)?.len() > 0
        {
            self.load_aof(&p)?;
            loaded = true;
        }
        if !loaded
            && let Some(r) = self.cfg.rdb.clone()
            && r.exists()
        {
            let snap = rdb_decode(&fs::read(&r)?)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            for (k, t) in &snap.exp {
                self.expires.set(k, *t);
            }
            self.map = snap.map;
            if let Some((p, _)) = &self.cfg.aof {
                // seed the AOF from the snapshot. By rename: a half-written log would win over the snapshot next time
                write_atomic(p, &snapshot_to_aof(&snapshot_of(self)), &self.cfg.io)?;
            }
        }
        if let Some((p, policy)) = self.cfg.aof.clone() {
            let file = OpenOptions::new().create(true).append(true).open(&p)?;
            sync_dir(&p, &self.cfg.io)?; // the file may be new
            let size = file.metadata()?.len();
            self.aof = Some(Aof {
                file,
                policy,
                size,
                unsynced: false,
                last_sync: Instant::now(),
                syncer: None,
            });
        }
        self.dirty = 0;
        self.stats = Stats {
            aof_truncated: self.stats.aof_truncated,
            ..Stats::default()
        };
        Ok(())
    }

    /// Replay: run each record through the normal dispatcher on a fake client (id 0). An unfinished record at the end
    /// (crash mid-append) ends the replay; the file is truncated back to the last complete record so new appends start
    /// clean. An unfinished MULTI at the tail is dropped too, so a transaction is all-or-nothing across crashes.
    /// Anything else (bytes that can never become a record, a command that fails) refuses to start and changes nothing.
    fn load_aof(&mut self, path: &Path) -> io::Result<()> {
        let data = fs::read(path)?;
        let lim = Limits {
            max_bulk: 512 << 20,
            max_array: 1 << 24,
            max_query: usize::MAX,
            ..Limits::default()
        };
        self.loading = true;
        let (mut off, mut multi_start) = (0usize, None);
        while off < data.len() {
            let corrupt = |why: String| {
                let msg = format!("AOF record at byte {off}: {why}");
                io::Error::new(io::ErrorKind::InvalidData, msg)
            };
            if data[off] != b'*' {
                return Err(corrupt("not a record".into()));
            }
            let parsed = parse_command(&data[off..], &lim).map_err(|e| corrupt(e.to_string()))?;
            let Some((args, used)) = parsed else {
                break;
            };
            if let Some(first) = args.first() {
                match up(first).as_str() {
                    "MULTI" => multi_start = Some(off),
                    "EXEC" | "DISCARD" => multi_start = None,
                    _ => {}
                }
                self.now = self.clock.now_ms();
                if let Out::R(reply) = self.dispatch(0, &args) {
                    let failed = |f: &Frame| matches!(f, Frame::Error(_));
                    if failed(&reply)
                        || matches!(&reply, Frame::Array(all) if all.iter().any(failed))
                    {
                        return Err(corrupt(format!("replay failed: {reply:?}")));
                    }
                }
            }
            self.log.clear();
            self.ready.clear();
            off += used;
        }
        self.loading = false;
        self.clients.remove(&0);
        let valid = multi_start.unwrap_or(off);
        if valid < data.len() {
            let file = OpenOptions::new().write(true).open(path)?;
            file.set_len(valid as u64)?;
            self.cfg.io.sync_all(IoOp::TruncateSync, &file)?;
            self.stats.aof_truncated = (data.len() - valid) as u64;
        }
        Ok(())
    }

    /// Append the pending records, then fsync according to the policy. `false` means the log is broken: a write or
    /// sync failed (now or earlier), so some of what ran may never reach the disk.
    fn flush_aof(&mut self) -> bool {
        if self.aof_failed.load(SeqCst) {
            return false;
        }
        if self.log.is_empty() {
            return true;
        }
        let mut bytes = Vec::new();
        for rec in self.log.drain(..) {
            bytes.extend(encode_cmd(&rec));
        }
        if let Some(rb) = &mut self.rewrite_buf {
            rb.extend_from_slice(&bytes);
        }
        if let Some(a) = &mut self.aof {
            let mut done = a.file.write_all(&bytes);
            if done.is_ok() {
                a.size += bytes.len() as u64;
                match a.policy {
                    Fsync::Always => {
                        done = self.cfg.io.sync_data(IoOp::AppendSync, &a.file);
                        self.stats.fsyncs += 1;
                    }
                    Fsync::EverySec => a.unsynced = true,
                    Fsync::No => {}
                }
            }
            if done.is_err() {
                self.aof_failed.store(true, SeqCst);
                return false;
            }
        }
        true
    }

    /// End of every loop iteration: persist, and only then release the replies. So under `Always` an acknowledged
    /// write has been synced. On a broken log the replies are dropped and `false` tells the executor to stop.
    pub(crate) fn commit(&mut self) -> bool {
        if !self.flush_aof() {
            self.outbox.clear();
            return false;
        }
        for (tx, reply) in self.outbox.drain(..) {
            let _ = tx.send(reply);
        }
        true
    }

    /// `everysec`: at most one fsync per second, on a helper thread so the executor never waits for the disk.
    /// While one is still running no second one starts.
    pub(crate) fn everysec_sync(&mut self) {
        let due = self.aof.as_ref().is_some_and(|a| {
            a.policy == Fsync::EverySec
                && a.unsynced
                && a.last_sync.elapsed() >= Duration::from_secs(1)
                && a.syncer.as_ref().is_none_or(|t| t.is_finished())
        });
        if !due {
            return;
        }
        self.join_syncer();
        let Some(a) = &mut self.aof else { return };
        (a.unsynced, a.last_sync) = (false, Instant::now());
        self.stats.fsyncs += 1; // counts attempts
        match a.file.try_clone() {
            Ok(f) => {
                let (failed, io) = (self.aof_failed.clone(), self.cfg.io.clone());
                a.syncer = Some(std::thread::spawn(move || {
                    if io.sync_data(IoOp::EverySecSync, &f).is_err() {
                        failed.store(true, SeqCst);
                    }
                }));
            }
            Err(_) => self.aof_failed.store(true, SeqCst),
        }
    }

    /// Wait for the helper thread, so that its failure (if any) is in `aof_failed` afterwards.
    pub(crate) fn join_syncer(&mut self) {
        if let Some(t) = self.aof.as_mut().and_then(|a| a.syncer.take()) {
            let told = self.cfg.io.at(IoOp::SyncerJoin);
            if t.join().is_err() || told.is_err() {
                self.aof_failed.store(true, SeqCst);
            }
        }
    }

    pub(crate) fn c_save(&mut self, _: u64, _: &[B]) -> R {
        let Some(p) = self.cfg.rdb.clone() else {
            return Err(Frame::err("ERR RDB persistence is not configured"));
        };
        if self.bg_save {
            // both would write the same temporary file
            return Err(Frame::err("ERR Background save already in progress"));
        }
        write_atomic(&p, &rdb_encode(&snapshot_of(self)), &self.cfg.io)
            .map_err(|e| Frame::err(format!("ERR {e}")))?;
        self.stats.saves += 1;
        self.saved_at_dirty = self.dirty;
        fr(Frame::ok())
    }

    pub(crate) fn c_bgsave(&mut self, _: u64, _: &[B]) -> R {
        let Some(p) = self.cfg.rdb.clone() else {
            return Err(Frame::err("ERR RDB persistence is not configured"));
        };
        if self.bg_save {
            return Err(Frame::err("ERR Background save already in progress"));
        }
        self.bg_save = true;
        self.bg_save_dirty = self.dirty;
        let (snap, tx, io) = (snapshot_of(self), self.tx.clone(), self.cfg.io.clone());
        std::thread::spawn(move || {
            let r = write_atomic(&p, &rdb_encode(&snap), &io).map_err(|e| e.to_string());
            let _ = tx.send(Msg::BgDone(Bg::Save, r));
        });
        fr(Frame::Simple("Background saving started".into()))
    }

    /// Background AOF rewrite: snapshot now, write the compact file on a thread, and meanwhile keep appending every new
    /// write to BOTH the old AOF and `rewrite_buf`. When the thread finishes, the buffered tail is appended to the new
    /// file and it is renamed over the old one. Nothing is lost whatever the interleaving.
    pub(crate) fn c_bgrewriteaof(&mut self, _: u64, _: &[B]) -> R {
        if self.cfg.aof.is_none() {
            return Err(Frame::err("ERR AOF is not enabled"));
        }
        if self.bg_rewrite {
            return Err(Frame::err(
                "ERR Background append only file rewriting already in progress",
            ));
        }
        if self.in_exec {
            self.rewrite_scheduled = true;
            return fr(Frame::Simple(
                "Background append only file rewriting scheduled".into(),
            ));
        }
        self.start_rewrite();
        fr(Frame::Simple(
            "Background append only file rewriting started".into(),
        ))
    }

    /// Must not run inside a transaction: the flush would write the records so far without their MULTI wrapper.
    pub(crate) fn start_rewrite(&mut self) {
        let Some((path, _)) = self.cfg.aof.clone() else {
            return;
        };
        // records executed before this point belong to the OLD file only (they are in the snapshot)
        if !self.flush_aof() {
            return;
        }
        self.bg_rewrite = true;
        self.rewrite_buf = Some(Vec::new());
        let (snap, tx) = (snapshot_of(self), self.tx.clone());
        std::thread::spawn(move || {
            let r = fs::write(path.with_extension("rewrite"), snapshot_to_aof(&snap))
                .map_err(|e| e.to_string());
            let _ = tx.send(Msg::BgDone(Bg::Rewrite, r));
        });
    }

    pub(crate) fn bg_done(&mut self, kind: Bg, res: Result<(), String>) {
        match kind {
            Bg::Save => {
                self.bg_save = false;
                if res.is_ok() {
                    self.saved_at_dirty = self.bg_save_dirty;
                    self.stats.saves += 1;
                }
            }
            Bg::Rewrite => {
                self.bg_rewrite = false;
                let tail = self.rewrite_buf.take().unwrap_or_default();
                let Some((path, _)) = self.cfg.aof.clone() else {
                    return;
                };
                let tmp = path.with_extension("rewrite");
                let swap = || -> io::Result<File> {
                    res.clone().map_err(io::Error::other)?;
                    let mut f = OpenOptions::new().append(true).open(&tmp)?;
                    f.write_all(&tail)?;
                    self.cfg.io.sync_all(IoOp::FileSync, &f)?;
                    fs::rename(&tmp, &path)?;
                    let _ = self.cfg.io.at(IoOp::RewriteRenamed);
                    // the same handle: reopening could fail and leave appends going to the replaced file
                    Ok(f)
                };
                match swap() {
                    Ok(file) => {
                        let size = file.metadata().map_or(0, |m| m.len());
                        if let Some(a) = &mut self.aof {
                            (a.file, a.size) = (file, size);
                        }
                        self.stats.rewrites += 1;
                        if sync_dir(&path, &self.cfg.io).is_err() {
                            self.aof_failed.store(true, SeqCst);
                        }
                    }
                    Err(_) => {
                        let _ = fs::remove_file(&tmp); // the old log is complete and still in use
                    }
                }
            }
        }
    }
}
