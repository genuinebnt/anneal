//! Recovery from what survived a crash. Logical: restore the snapshot and re-execute every logged transaction.
//! Physical and physiological: ANALYSIS (who finished), REDO from the redo start point (guarded by the page LSN, so
//! it is idempotent), UNDO of the losers newest-first, skipping what compensation records already undid.

use std::collections::{BTreeMap, HashSet};

use crate::db::Image;
use crate::records::{Op, Page, Rec, SLOTS, Scheme};

#[derive(Default, Clone, Copy)]
pub(crate) struct RecStats {
    pub(crate) scanned: u64,
    pub(crate) redone: u64,
    pub(crate) undone: u64,
}

pub(crate) fn recover(img: &Image, scheme: Scheme, resolve_seq: bool) -> (Vec<Page>, RecStats) {
    let mut pages = img.disk.pages.clone();
    let mut st = RecStats::default();
    if scheme == Scheme::Logical {
        // restore the consistent snapshot, then re-execute the commands of every logged (= committed) transaction in order
        let (ckpt, mut seq) = img.disk.master.map_or((0, 0), |m| (m.ckpt_lsn, m.seq));
        for r in &img.log {
            if let Rec::Logic { lsn, ops, .. } = r {
                if *lsn <= ckpt {
                    continue;
                }
                st.scanned += 1;
                for &op in ops {
                    st.redone += 1;
                    replay_cmd(&mut pages, &mut seq, op);
                }
            }
        }
        return (pages, st);
    }
    let (redo_start, scan_start) = img
        .disk
        .master
        .map_or((0, 0), |m| (m.redo_start, m.scan_start));
    // ANALYSIS: which transactions completed (commit or end record)?
    let mut done: HashSet<u32> = HashSet::new();
    for r in img.log.iter().filter(|r| r.lsn() >= scan_start) {
        if let Rec::Commit { tx, .. } | Rec::End { tx, .. } = r {
            done.insert(*tx);
        }
    }
    // REDO: repeat history, guarded by the page LSN (idempotent)
    for r in img.log.iter().filter(|r| r.lsn() >= redo_start) {
        st.scanned += 1;
        match r {
            Rec::Physio {
                lsn,
                page,
                slot,
                op,
                ..
            } if pages[*page].lsn < *lsn => {
                pages[*page].v[*slot] = op.apply(pages[*page].v[*slot]);
                pages[*page].lsn = *lsn;
                st.redone += 1;
            }
            Rec::Phys {
                lsn, page, after, ..
            } if pages[*page].lsn < *lsn => {
                pages[*page].v.clone_from(after);
                pages[*page].lsn = *lsn;
                st.redone += 1;
            }
            _ => {}
        }
    }
    // UNDO: losers, newest update first, skipping updates that CLRs already compensated
    let mut loser_ups: BTreeMap<u32, (Vec<&Rec>, usize)> = BTreeMap::new();
    for r in img
        .log
        .iter()
        .filter(|r| r.lsn() >= scan_start && !done.contains(&r.tx()))
    {
        let is_clr = matches!(
            r,
            Rec::Physio { clr: true, .. } | Rec::Phys { clr: true, .. }
        );
        if matches!(r, Rec::Physio { .. } | Rec::Phys { .. }) {
            let e = loser_ups.entry(r.tx()).or_default();
            if is_clr { e.1 += 1 } else { e.0.push(r) }
        }
    }
    for (_, (ups, clrs)) in loser_ups {
        for r in ups.iter().rev().skip(clrs) {
            match r {
                Rec::Physio { page, slot, op, .. } => {
                    pages[*page].v[*slot] = op.undo(pages[*page].v[*slot])
                }
                Rec::Phys { page, before, .. } => pages[*page].v.clone_from(before),
                _ => unreachable!(),
            }
            st.undone += 1;
        }
    }
    let _ = resolve_seq;
    (pages, st)
}

pub(crate) fn replay_cmd(pages: &mut [Page], seq: &mut i64, op: Op) {
    match op {
        Op::Add(k, d) => pages[k / SLOTS].v[k % SLOTS] += d,
        Op::Set(k, v) => pages[k / SLOTS].v[k % SLOTS] = v,
        Op::SetSeq(k) => {
            *seq += 1;
            pages[k / SLOTS].v[k % SLOTS] = *seq;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Db, TxSpec};
    use crate::records::Ck;

    fn one_tx(scheme: Scheme, crash_at: Option<usize>) -> Db {
        let mut db = Db::new(scheme, Ck::None, 1, crash_at, false);
        let _ = db.run(&[TxSpec {
            ops: vec![Op::Add(7, 4), Op::Set(600, 9)],
            abort: false,
        }]);
        db
    }

    #[test]
    fn a_committed_transaction_survives_and_an_uncommitted_one_does_not() {
        for scheme in [Scheme::Physical, Scheme::Physiological, Scheme::Logical] {
            let (pages, _) = recover(&one_tx(scheme, None).image(), scheme, true);
            assert_eq!(
                (pages[0].v[7], pages[1].v[600 - SLOTS]),
                (4, 9),
                "{scheme:?}"
            );
        }
        // Crash on the commit record's flush: the transaction is a loser and nothing of it survives.
        let db = one_tx(Scheme::Physiological, Some(5));
        assert!(db.commits.is_empty());
        let (pages, _) = recover(&db.image(), Scheme::Physiological, true);
        assert!(pages.iter().all(|p| p.v.iter().all(|&v| v == 0)));
    }

    #[test]
    fn logical_recovery_re_executes_commands() {
        let mut pages = crate::records::blank_pages();
        let mut seq = 10;
        replay_cmd(&mut pages, &mut seq, Op::SetSeq(3));
        replay_cmd(&mut pages, &mut seq, Op::Add(3, 1));
        assert_eq!((pages[0].v[3], seq), (12, 11));
    }
}
