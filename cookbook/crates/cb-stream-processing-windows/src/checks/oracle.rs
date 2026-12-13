//! The oracles: batch code that shares only `Kind::assign` with the engine. A batch GROUP BY, a brute-force replay of
//! an operator's consumption trace, and the check that the history which took effect is exactly the input log.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Agg, Kind, Msg, Operator, Rec, WinKey};
use crate::runtime::Runtime;

/// Batch GROUP BY over all records, leaving out the (record id, window start) pairs in `dropped`.
pub(crate) fn batch_windows(
    log: &[Vec<Rec>],
    kind: Kind,
    dropped: &BTreeSet<(u32, i64)>,
) -> BTreeMap<WinKey, Agg> {
    let mut out: BTreeMap<WinKey, Agg> = BTreeMap::new();
    if let Kind::Session { gap } = kind {
        assert!(dropped.is_empty());
        let mut by_key: BTreeMap<u32, Vec<(i64, i64)>> = BTreeMap::new();
        for r in log.iter().flatten() {
            by_key.entry(r.key).or_default().push((r.ts, r.val));
        }
        for (key, mut rows) in by_key {
            rows.sort();
            let mut i = 0;
            while i < rows.len() {
                let mut j = i;
                let mut agg = Agg::EMPTY;
                agg.add(rows[i].1);
                while j + 1 < rows.len() && rows[j + 1].0 - rows[j].0 < gap {
                    j += 1;
                    agg.add(rows[j].1);
                }
                out.insert((key, rows[i].0, rows[j].0 + gap), agg);
                i = j + 1;
            }
        }
    } else {
        for r in log.iter().flatten() {
            for (s, e) in kind.assign(r.ts) {
                if !dropped.contains(&(r.id, s)) {
                    out.entry((r.key, s, e)).or_insert(Agg::EMPTY).add(r.val);
                }
            }
        }
    }
    out
}
/// Replays an operator's consumption trace and calls `f(record, watermark in force)`; the watermark is the brute-force minimum over channels.
pub(crate) fn walk_trace(
    trace: &[(usize, Msg)],
    partitions: usize,
    mut f: impl FnMut(usize, Rec, i64),
) {
    let mut wm = vec![i64::MIN; partitions];
    for &(ch, m) in trace {
        match m {
            Msg::Watermark(w) => wm[ch] = w,
            Msg::Record(r) => f(ch, r, *wm.iter().min().unwrap()),
            Msg::Barrier(_) => unreachable!("barriers are not traced"),
        }
    }
}
/// The history that took effect must contain every input record exactly once, in partition order, with every watermark exactly where the source put it.
pub(crate) fn check_effective_history<O: Operator>(rt: &Runtime<O>) {
    for o in 0..rt.cfg.ops {
        let mut got: Vec<Vec<Rec>> = vec![vec![]; rt.log.len()];
        for &(ch, m) in &rt.traces[o] {
            match m {
                Msg::Record(r) => got[ch].push(r),
                Msg::Watermark(w) => {
                    // The source sends watermark w right after the FIRST record with ts == w + B + 1, which must have been a new maximum; the final
                    // watermark follows the last record. On a FIFO channel, exactly the records routed here up to that point must have arrived.
                    let sent_before = if w == i64::MAX {
                        &rt.log[ch][..]
                    } else {
                        let ts = w + rt.cfg.bound + 1;
                        let k = rt.log[ch]
                            .iter()
                            .position(|r| r.ts == ts)
                            .expect("watermark value comes from a real record");
                        assert!(
                            rt.log[ch][..k].iter().all(|r| r.ts < ts),
                            "only a new maximum advances the watermark"
                        );
                        &rt.log[ch][..=k]
                    };
                    let want = sent_before.iter().filter(|r| rt.route(r) == o).count();
                    assert_eq!(
                        got[ch].len(),
                        want,
                        "operator {o}: watermark {w} of partition {ch} is out of place"
                    );
                }
                Msg::Barrier(_) => unreachable!("barriers are not traced"),
            }
        }
        for (p, got) in got.iter().enumerate() {
            let want: Vec<Rec> = rt.log[p]
                .iter()
                .copied()
                .filter(|r| rt.route(r) == o)
                .collect();
            assert!(
                *got == want,
                "operator {o}, partition {p}: effective input differs from the log ({} vs {} records)",
                got.len(),
                want.len()
            );
        }
    }
}
/// Expected drops for tumbling/sliding windows: (record id, window start) pairs, and the ids dropped from every window.
pub(crate) fn expected_drops<O: Operator>(
    rt: &Runtime<O>,
    kind: Kind,
    lateness: i64,
) -> (BTreeSet<(u32, i64)>, Vec<u32>) {
    let (mut pairs, mut side) = (BTreeSet::new(), vec![]);
    for t in &rt.traces {
        walk_trace(t, rt.log.len(), |_, r, w| {
            let wins = kind.assign(r.ts);
            let mut lost = 0;
            for &(s, e) in &wins {
                // w >= (e - 1) + lateness, written without the engine's helper; i128 because w may still be i64::MIN
                if w == i64::MAX || w as i128 - lateness as i128 >= (e - 1) as i128 {
                    pairs.insert((r.id, s));
                    lost += 1;
                }
            }
            if lost == wins.len() {
                side.push(r.id);
            }
        });
    }
    side.sort();
    (pairs, side)
}
pub(crate) fn totals_per_key(table: &BTreeMap<WinKey, Agg>) -> BTreeMap<u32, (u64, i64)> {
    let mut m: BTreeMap<u32, (u64, i64)> = BTreeMap::new();
    for (k, a) in table {
        let e = m.entry(k.0).or_default();
        e.0 += a.count;
        e.1 += a.sum;
    }
    m
}
pub(crate) fn sorted<T: Ord + Clone>(v: &[T]) -> Vec<T> {
    let mut v = v.to_vec();
    v.sort();
    v
}
