//! The post-hoc oracle. It decides "committed" from each transaction's primary row alone, and re-derives the rest:
//! no stranded lock or orphaned data, atomicity, snapshot reads, consistent audits, first-committer-wins and
//! conservation of money.

use crate::percolator::client::{Kind, Txn};
use crate::percolator::sim::{PRun, recover};
use crate::percolator::store::WriteRec;
use crate::{INITIAL, Ts};

/// The post-hoc oracle. It decides "committed" from the primary row alone and re-derives everything else.
pub fn verify_percolator(run: &mut PRun) -> Result<(), String> {
    recover(&mut run.store);
    let s = &run.store;
    if let Some((k, start)) = s.dangling.get() {
        return Err(format!(
            "a reader followed a WRITE record of key {k} to data of start_ts {start}, which was rolled back"
        ));
    }
    for (k, row) in s.rows.iter().enumerate() {
        if let Some(l) = &row.lock {
            return Err(format!("stranded lock on {k} from ts {}", l.start));
        }
        for start in row.data.keys() {
            if !row
                .write
                .values()
                .any(|w| *w == WriteRec::Put { start: *start })
            {
                return Err(format!("orphaned data at key {k} start_ts {start}"));
            }
        }
    }
    // committed transactions according to their primaries
    let mut committed: Vec<(Ts, &Txn)> = vec![];
    for (_, t, reported) in &run.history {
        let Some(&(primary, _)) = t.writes.first() else {
            continue;
        };
        let commit = s.rows[primary as usize]
            .write
            .iter()
            .find(|(_, w)| **w == WriteRec::Put { start: t.start })
            .map(|(c, _)| *c);
        if reported.is_some_and(|ok| ok != commit.is_some()) {
            return Err(format!(
                "client of ts {} was told committed={reported:?} but the primary says {}",
                t.start,
                commit.is_some()
            ));
        }
        // ATOMICITY: all writes visible at the same commit_ts, or none at all
        for &(k, v) in &t.writes {
            let row = &s.rows[k as usize];
            let here = row
                .write
                .iter()
                .find(|(_, w)| **w == WriteRec::Put { start: t.start })
                .map(|(c, _)| *c);
            if here != commit || (commit.is_some() && row.data.get(&t.start) != Some(&v)) {
                return Err(format!(
                    "atomicity: txn {} has commit {commit:?} on its primary but {here:?} on key {k}",
                    t.start
                ));
            }
        }
        if let Some(c) = commit {
            committed.push((c, t));
        }
    }
    committed.sort_by_key(|(c, _)| *c);
    // SNAPSHOT READS: every read by every transaction (committed or not) equals the last commit before its start_ts
    for (kind, t, _) in &run.history {
        for &(k, got) in &t.reads {
            let want = committed
                .iter()
                .filter(|(c, _)| *c < t.start)
                .filter_map(|(_, w)| w.writes.iter().find(|(wk, _)| *wk == k))
                .next_back()
                .map_or(INITIAL, |&(_, v)| v);
            if got != want {
                return Err(format!(
                    "snapshot read: ts {} read {got} from key {k}, history says {want}",
                    t.start
                ));
            }
        }
        if *kind == Kind::Audit && t.reads.len() == s.rows.len() {
            let total: i64 = t.reads.iter().map(|r| r.1).sum();
            if total != INITIAL * s.rows.len() as i64 {
                return Err(format!("audit at ts {} saw total {total}", t.start));
            }
        }
    }
    // FIRST COMMITTER WINS: overlapping committed transactions never wrote the same key
    for (i, (ca, a)) in committed.iter().enumerate() {
        for (cb, b) in &committed[i + 1..] {
            let overlap = a.start < *cb && b.start < *ca;
            if overlap
                && a.writes
                    .iter()
                    .any(|(k, _)| b.writes.iter().any(|(k2, _)| k == k2))
            {
                return Err(format!(
                    "lost update: txns {} and {} overlap and wrote a common key",
                    a.start, b.start
                ));
            }
        }
    }
    let end = s.tso + 1;
    let total: i64 = (0..s.rows.len() as u32)
        .map(|k| s.snapshot_value(k, end))
        .sum();
    if total != INITIAL * s.rows.len() as i64 {
        return Err(format!("money not conserved: {total}"));
    }
    run.store.st.committed = committed.len() as u64;
    run.store.st.audits = run
        .history
        .iter()
        .filter(|(k, _, r)| *k == Kind::Audit && *r == Some(true))
        .count() as u64;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::percolator::sim::run_percolator;
    use crate::percolator::store::Bug;

    #[test]
    fn the_oracle_accepts_a_correct_run_and_counts_its_commits() {
        let mut r = run_percolator(11, 12, Bug::None);
        assert_eq!(verify_percolator(&mut r), Ok(()));
        assert!(r.store.st.committed > 0);
    }

    #[test]
    fn the_oracle_notices_money_that_appears_from_nowhere() {
        let mut r = run_percolator(11, 12, Bug::None);
        let row = &mut r.store.rows[5];
        let (&start, _) = row.data.iter().next_back().unwrap();
        *row.data.get_mut(&start).unwrap() += 1;
        assert!(verify_percolator(&mut r).is_err());
    }
}
