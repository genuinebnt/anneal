//! The k-way merge behind compaction: sorted runs, newest first, through a min-heap; the newest version of a key
//! wins and tombstones are dropped only when asked.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::record::Entry;

/// k-way merge. `sources` are sorted runs ordered NEWEST FIRST. The heap is a min-heap on (key, source index), so for equal keys the
/// newest source pops first and every later copy is a shadowed older version to discard. Tombstones may be dropped only when the
/// merge covers every older table (otherwise the delete would "resurrect" an old value).
pub(crate) fn merge_sources(sources: Vec<Vec<Entry>>, drop_tombstones: bool) -> Vec<Entry> {
    let mut iters: Vec<_> = sources.into_iter().map(|s| s.into_iter()).collect();
    let mut heap = BinaryHeap::new();
    for (i, it) in iters.iter_mut().enumerate() {
        if let Some((k, v)) = it.next() {
            heap.push(Reverse((k, i, v)));
        }
    }
    let mut out = Vec::new();
    while let Some(Reverse((key, src, val))) = heap.pop() {
        if let Some((k, v)) = iters[src].next() {
            heap.push(Reverse((k, src, v)));
        }
        while heap.peek().is_some_and(|Reverse((k, _, _))| *k == key) {
            if let Some(Reverse((_, s, _))) = heap.pop()
                && let Some((k, v)) = iters[s].next()
            {
                heap.push(Reverse((k, s, v)));
            }
        }
        if !(drop_tombstones && val.is_none()) {
            out.push((key, val));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(pairs: &[(&str, Option<&str>)]) -> Vec<Entry> {
        pairs
            .iter()
            .map(|(k, v)| (k.as_bytes().to_vec(), v.map(|v| v.as_bytes().to_vec())))
            .collect()
    }

    #[test]
    fn the_newest_source_wins_for_each_key() {
        let newest = run(&[("b", Some("3"))]);
        let middle = run(&[("a", Some("2")), ("b", Some("2"))]);
        let oldest = run(&[("a", Some("1")), ("b", Some("1")), ("c", Some("1"))]);
        assert_eq!(
            merge_sources(vec![newest, middle, oldest], true),
            run(&[("a", Some("2")), ("b", Some("3")), ("c", Some("1"))])
        );
    }

    #[test]
    fn a_tombstone_shadows_older_values_and_is_kept_unless_asked() {
        let sources = || {
            vec![
                run(&[("a", None)]),
                run(&[("a", Some("old")), ("b", Some("x"))]),
            ]
        };
        assert_eq!(
            merge_sources(sources(), false),
            run(&[("a", None), ("b", Some("x"))])
        );
        assert_eq!(merge_sources(sources(), true), run(&[("b", Some("x"))]));
        assert!(merge_sources(vec![], true).is_empty());
    }
}
