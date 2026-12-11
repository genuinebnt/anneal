//! Redo: bring a disk that may hold torn and out-of-date pages up to date from the log.

use crate::engine::{Crashed, Db, Protect};
use crate::page::Page;
use crate::wal::{Rec, Wal};

#[derive(Debug, PartialEq, Eq)]
pub enum RecoverError {
    /// A delta record needs a page whose checksum fails: the page was torn and the log has no image of it to start from.
    TornPage { page: usize, lsn: u64 },
}

/// Apply the records with LSN in `from..=to` to `pool`. Images replace the page outright. A delta is applied only if the page is
/// intact and has not already got it (its LSN is below the record's), which makes redo safe to run over pages that are partly or
/// fully up to date, and safe to run again after a crash during recovery.
pub fn replay(pool: &mut [Page], dirty: &mut [bool], recs: &[Rec], from: u64, to: u64) -> Result<(), RecoverError> {
    for rec in recs.iter().filter(|r| r.lsn() >= from && r.lsn() <= to) {
        match rec {
            Rec::Image { page, data, .. } => {
                pool[*page as usize] = *data;
                dirty[*page as usize] = true;
            }
            Rec::Delta { lsn, page, slot, op, .. } => {
                let p = &mut pool[*page as usize];
                if !p.ok() {
                    return Err(RecoverError::TornPage { page: *page as usize, lsn: *lsn });
                }
                if (p.lsn() as u64) < *lsn {
                    p.apply(*slot as usize, *op);
                    p.seal(*lsn as u32);
                    dirty[*page as usize] = true;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn next_xid_and_clock(recs: &[Rec]) -> (u32, u64) {
    let mut xid = 1;
    let mut clock = 0;
    for r in recs {
        match r {
            Rec::Delta { xid: x, .. } | Rec::Image { xid: x, .. } => xid = xid.max(x + 1),
            Rec::Commit { xid: x, time, .. } => {
                xid = xid.max(x + 1);
                clock = clock.max(*time);
            }
            _ => {}
        }
    }
    (xid, clock)
}

/// Crash recovery. With the doublewrite buffer, first replace any damaged page with its copy from the doublewrite area; then redo the
/// log from the last completed checkpoint's redo pointer; then take a checkpoint so the work is not repeated.
pub fn recover(c: Crashed, mode: Protect) -> Result<Db, RecoverError> {
    let mut disk = c.disk;
    if mode == Protect::Doublewrite {
        for (p, copy) in disk.dw.clone() {
            if !disk.pages[p].ok() && copy.ok() {
                disk.pages[p] = copy;
            }
        }
        disk.dw.clear();
    }
    let mut pool = disk.pages.clone();
    let mut dirty = vec![false; pool.len()];
    replay(&mut pool, &mut dirty, &c.wal, disk.control.redo, u64::MAX)?;
    let (xid, clock) = next_xid_and_clock(&c.wal);
    let tli = disk.control.tli;
    let flushed = c.wal.len();
    let mut db = Db::from_parts(disk, pool, dirty, Wal { recs: c.wal, flushed }, mode, tli, xid, clock);
    db.checkpoint().expect("no crash is armed during recovery");
    Ok(db)
}
