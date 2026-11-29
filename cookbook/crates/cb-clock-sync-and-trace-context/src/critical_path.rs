//! Rebuild a trace's tree from (span id, parent id) alone, then find its critical path: walk back from the end
//! of each span, hand the time to the child that finished last, and keep the gaps as the span's own time. The
//! segments tile the root's interval exactly, and `check_tiling` proves it.

use std::collections::{HashMap, HashSet};

use crate::services::Span;

pub(crate) struct Tree {
    pub(crate) spans: Vec<Span>,
    kids: Vec<Vec<usize>>,
    pub(crate) root: usize,
    pub(crate) external_parent: bool,
}

/// Rebuild the tree of one trace from (span id, parent id) alone and validate it.
pub(crate) fn build_tree(spans: Vec<Span>) -> Tree {
    let index: HashMap<u64, usize> = spans
        .iter()
        .enumerate()
        .map(|(i, s)| (s.span_id, i))
        .collect();
    assert_eq!(index.len(), spans.len(), "span ids unique within a trace");
    let mut kids = vec![Vec::new(); spans.len()];
    let mut roots = Vec::new();
    for (i, s) in spans.iter().enumerate() {
        match s.parent.and_then(|p| index.get(&p)) {
            Some(&p) => kids[p].push(i),
            None => roots.push(i), // no parent, or the parent lives outside our system (external caller)
        }
    }
    assert_eq!(roots.len(), 1, "exactly one root per trace");
    let root = roots[0];
    for (p, ks) in kids.iter().enumerate() {
        for &c in ks {
            assert_eq!(spans[c].trace_id, spans[p].trace_id);
            assert!(
                spans[c].start >= spans[p].start && spans[c].end <= spans[p].end,
                "child interval inside parent"
            );
        }
    }
    // Reachability: every span hangs off the root (no cycles / islands).
    let mut seen = HashSet::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        assert!(seen.insert(n), "cycle");
        stack.extend(&kids[n]);
    }
    assert_eq!(seen.len(), spans.len());
    let external_parent = spans[root].parent.is_some();
    Tree {
        spans,
        kids,
        root,
        external_parent,
    }
}

type Seg = (usize, u64, u64); // (span index, from, to)

/// Walk backwards from the span's end: the last-finishing child that ended no later than the cursor owns the
/// time up to its end; anything uncovered is this span's own time.
fn critical_path(t: &Tree, i: usize, out: &mut Vec<Seg>) {
    let s = &t.spans[i];
    let mut cursor = s.end;
    let mut cands = t.kids[i].clone();
    loop {
        let next = cands
            .iter()
            .copied()
            .filter(|&c| t.spans[c].end <= cursor)
            .max_by_key(|&c| (t.spans[c].end, std::cmp::Reverse(t.spans[c].start)));
        let Some(c) = next else {
            if cursor > s.start {
                out.push((i, s.start, cursor));
            }
            return;
        };
        if t.spans[c].end < cursor {
            out.push((i, t.spans[c].end, cursor)); // gap after the child: the parent was working
        }
        critical_path(t, c, out);
        cursor = t.spans[c].start;
        cands.retain(|&x| x != c);
    }
}

pub(crate) fn path_of(t: &Tree) -> Vec<Seg> {
    let mut segs = Vec::new();
    critical_path(t, t.root, &mut segs);
    segs.sort_by_key(|s| (s.1, s.2));
    segs
}

pub(crate) fn check_tiling(t: &Tree, segs: &[Seg]) {
    let root = &t.spans[t.root];
    assert_eq!(segs.first().unwrap().1, root.start);
    assert_eq!(segs.last().unwrap().2, root.end);
    for w in segs.windows(2) {
        assert_eq!(
            w[0].2, w[1].1,
            "segments must tile the root interval without gap or overlap"
        );
    }
    for &(i, a, b) in segs {
        assert!(t.spans[i].start <= a && b <= t.spans[i].end && a < b);
    }
    let total: u64 = segs.iter().map(|s| s.2 - s.1).sum();
    assert_eq!(total, root.end - root.start);
}

pub(crate) fn print_tree(t: &Tree, i: usize, depth: usize, on_path: &HashSet<usize>) {
    let s = &t.spans[i];
    println!(
        "    {}{} [{:3},{:3}] {}{}",
        "  ".repeat(depth),
        s.svc,
        s.start,
        s.end,
        s.end - s.start,
        if on_path.contains(&i) {
            "  <- critical"
        } else {
            ""
        }
    );
    let mut ks = t.kids[i].clone();
    ks.sort_by_key(|&k| t.spans[k].start);
    for k in ks {
        print_tree(t, k, depth + 1, on_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(id: u64, parent: Option<u64>, start: u64, end: u64) -> Span {
        Span {
            trace_id: 7,
            span_id: id,
            parent,
            svc: "s",
            start,
            end,
            flags: 1,
            tracestate_in: vec![],
        }
    }

    #[test]
    fn a_span_with_no_children_is_all_self_time() {
        let t = build_tree(vec![span(1, None, 5, 9)]);
        assert_eq!(path_of(&t), vec![(0, 5, 9)]);
    }

    #[test]
    fn of_two_parallel_children_only_the_later_one_counts() {
        let t = build_tree(vec![
            span(1, None, 0, 10),
            span(2, Some(1), 1, 4),
            span(3, Some(1), 2, 8),
        ]);
        let segs = path_of(&t);
        assert_eq!(segs, vec![(0, 0, 2), (2, 2, 8), (0, 8, 10)]);
        check_tiling(&t, &segs);
    }

    #[test]
    fn a_parent_outside_the_trace_still_gives_one_root() {
        let t = build_tree(vec![span(2, Some(99), 0, 10), span(3, Some(2), 1, 9)]);
        assert!(t.external_parent);
        assert_eq!(t.spans[t.root].span_id, 2);
    }

    #[test]
    #[should_panic(expected = "exactly one root per trace")]
    fn two_roots_are_rejected() {
        build_tree(vec![span(1, None, 0, 5), span(2, None, 0, 5)]);
    }
}
