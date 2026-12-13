//! Point-in-time recovery: a base backup taken while the database runs, a WAL archive, and a restore that stops where you ask.

use crate::engine::{Control, Db, DbError, Disk, Protect};
use crate::page::Page;
use crate::recover::{RecoverError, next_xid_and_clock, replay};
use crate::wal::{Rec, Wal};
use std::collections::BTreeMap;

/// Records per archive segment (Postgres: 16 MiB of log). Only complete segments are archived until a segment switch is forced.
pub const SEGMENT: u64 = 16;

pub struct Timeline {
    /// (parent timeline, the LSN at which this one forked off it).
    pub parent: Option<(u32, u64)>,
    pub start: u64,
    pub recs: Vec<Rec>,
}

#[derive(Default)]
pub struct Archive {
    pub tl: BTreeMap<u32, Timeline>,
}

impl Archive {
    pub fn new() -> Archive {
        let mut a = Archive::default();
        a.tl.insert(1, Timeline { parent: None, start: 1, recs: vec![] });
        a
    }

    /// The last LSN archived on one timeline.
    pub fn end(&self, tli: u32) -> u64 {
        let t = &self.tl[&tli];
        t.start - 1 + t.recs.len() as u64
    }

    /// `archive_command`: copy finished segments. With `force`, also the partial one (a segment switch or `archive_timeout`).
    pub fn archive(&mut self, db: &Db, force: bool) {
        let flushed = db.wal.flushed as u64;
        let upto = if force { flushed } else { flushed / SEGMENT * SEGMENT };
        let t = self.tl.get_mut(&db.tli).expect("the database's timeline is registered");
        let have = t.start - 1 + t.recs.len() as u64;
        for lsn in have + 1..=upto {
            t.recs.push(db.wal.recs[lsn as usize - 1].clone());
        }
    }

    /// Every record from the start of history to `upto` along the path that ends on `tli`: the parent's records up to the fork, then
    /// this timeline's own.
    pub fn path(&self, tli: u32, upto: u64) -> Vec<Rec> {
        let t = &self.tl[&tli];
        let mut out = match t.parent {
            Some((p, fork)) => self.path(p, fork.min(upto)),
            None => vec![],
        };
        out.extend(t.recs.iter().filter(|r| r.lsn() <= upto).cloned());
        out
    }
}

/// A backup copied while the database kept running: pages were copied one at a time at different moments, and a copy may even have been
/// taken in the middle of a page write. It is consistent only after replaying the log from `redo` to at least `end`.
pub struct Backup {
    pub pages: Vec<Page>,
    pub redo: u64,
    pub tli: u32,
    pub end: u64,
}

impl Backup {
    /// Copy one data file's page while the database runs. With `mid_write`, the copy catches the page halfway through a write:
    /// the sectors in the mask come from the version being written (the buffer), the rest from the one on disk.
    pub fn copy_page(&mut self, db: &Db, p: usize, mid_write: Option<u8>) {
        self.pages[p] = match mid_write {
            None => db.disk.pages[p],
            Some(mask) => Page::torn(&db.disk.pages[p], &db.pool[p], mask),
        };
    }
}

/// `pg_backup_start`: an immediate checkpoint fixes the point from which the log must be replayed.
pub fn backup_start(db: &mut Db) -> Result<Backup, DbError> {
    db.checkpoint()?;
    Ok(Backup { pages: db.disk.pages.clone(), redo: db.disk.control.redo, tli: db.tli, end: 0 })
}

/// `pg_backup_stop`: flush the log; the backup is usable once the log up to here is archived.
pub fn backup_stop(db: &mut Db, b: &mut Backup) {
    db.wal.flush_all();
    b.end = db.wal.end();
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Replay everything that was archived.
    Latest,
    Lsn(u64),
    /// The last transaction that committed at or before this time.
    Time(u64),
    /// Up to and including this transaction's commit, or (inclusive false) up to just before its first change.
    Xid { xid: u32, inclusive: bool },
    Name(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum RestoreError {
    /// The archive ends before the target, or has a gap.
    TargetNotReached,
    /// Recovery would stop before the backup's end: the pages may be inconsistent.
    NotConsistent { stop: u64, backup_end: u64 },
    Redo(RecoverError),
}

fn stop_lsn(path: &[Rec], target: &Target) -> Option<u64> {
    let last = path.last().map(|r| r.lsn()).unwrap_or(0);
    match target {
        Target::Latest => Some(last),
        Target::Lsn(x) => (*x <= last).then_some(*x),
        Target::Time(t) => {
            // the last commit at or before t; if the first commit is already later, nothing committed yet
            let mut stop = None;
            for r in path {
                if let Rec::Commit { lsn, time, .. } = r {
                    if time <= t {
                        stop = Some(*lsn);
                    } else {
                        break;
                    }
                }
            }
            stop
        }
        Target::Xid { xid, inclusive } => {
            if *inclusive {
                path.iter().find_map(|r| match r {
                    Rec::Commit { lsn, xid: x, .. } if x == xid => Some(*lsn),
                    _ => None,
                })
            } else {
                path.iter().find_map(|r| match r {
                    Rec::Delta { lsn, xid: x, .. } | Rec::Image { lsn, xid: x, .. } if x == xid => Some(lsn - 1),
                    _ => None,
                })
            }
        }
        Target::Name(n) => path.iter().find_map(|r| match r {
            Rec::Point { lsn, name } if name == n => Some(*lsn),
            _ => None,
        }),
    }
}

/// Restore: start from the backup's pages, replay the archived log along the path to timeline `tli` until the target, then promote:
/// the result is a new database on a new timeline that forks from the old one at the stop LSN.
pub fn restore(b: &Backup, archive: &mut Archive, tli: u32, target: &Target, mode: Protect) -> Result<Db, RestoreError> {
    let path = archive.path(tli, u64::MAX);
    let stop = stop_lsn(&path, target).ok_or(RestoreError::TargetNotReached)?;
    if stop < b.end {
        return Err(RestoreError::NotConsistent { stop, backup_end: b.end });
    }
    let recs: Vec<Rec> = path.into_iter().filter(|r| r.lsn() <= stop).collect();
    if recs.last().map(|r| r.lsn()).unwrap_or(0) < stop || recs.len() as u64 != stop {
        return Err(RestoreError::TargetNotReached); // a gap in the archive
    }
    let mut pool = b.pages.clone();
    let mut dirty = vec![false; pool.len()];
    replay(&mut pool, &mut dirty, &recs, b.redo, stop).map_err(RestoreError::Redo)?;
    // Promote: a new timeline forks here, and the abandoned future of the old one stays in the archive under its own number.
    let new_tli = archive.tl.keys().max().unwrap() + 1;
    archive.tl.insert(new_tli, Timeline { parent: Some((tli, stop)), start: stop + 1, recs: vec![] });
    let (xid, clock) = next_xid_and_clock(&recs);
    let disk = Disk { pages: b.pages.clone(), dw: vec![], control: Control { ckpt_lsn: 0, redo: b.redo, tli: new_tli } };
    let flushed = recs.len();
    let mut db = Db::from_parts(disk, pool, dirty, Wal { recs, flushed }, mode, new_tli, xid, clock);
    db.checkpoint().expect("no crash is armed during recovery");
    Ok(db)
}
