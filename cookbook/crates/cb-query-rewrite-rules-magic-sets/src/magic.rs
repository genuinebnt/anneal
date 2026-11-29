//! Magic sets. Semi-naive evaluation of the recursive ancestor program, the magic-set rewrite that derives facts only
//! for bindings reachable from the source, a DFS oracle, and the same idea on a correlated COUNT view.

use std::collections::{HashMap, HashSet};

use crate::qgm::Db;

/// Semi-naive evaluation of `anc(X,Y) :- edge(X,Y). anc(X,Y) :- edge(X,Z), anc(Z,Y).` restricted to start nodes accepted by `allowed`.
/// Work counts every (edge, delta fact) join probe, the usual measure of Datalog evaluation effort.
pub(crate) fn ancestors(
    edges: &[(usize, usize)],
    n: usize,
    allowed: &dyn Fn(usize) -> bool,
) -> (HashSet<(usize, usize)>, u64) {
    let mut incoming: Vec<Vec<usize>> = vec![vec![]; n]; // incoming[z] = all x with edge x -> z (and x allowed)
    let mut anc: HashSet<(usize, usize)> = HashSet::new();
    let mut delta: Vec<(usize, usize)> = vec![];
    let mut work = 0u64;
    for &(x, z) in edges.iter().filter(|(x, _)| allowed(*x)) {
        incoming[z].push(x);
        work += 1;
        if anc.insert((x, z)) {
            delta.push((x, z));
        }
    }
    while !delta.is_empty() {
        let mut next = vec![];
        for (z, y) in delta {
            for &x in &incoming[z] {
                work += 1;
                if anc.insert((x, y)) {
                    next.push((x, y));
                }
            }
        }
        delta = next;
    }
    (anc, work)
}

/// `magic(s). magic(Z) :- magic(X), edge(X,Z).` plus the guarded ancestor rules; returns (anc_magic facts, magic set, total work).
pub(crate) fn magic_ancestors(
    edges: &[(usize, usize)],
    n: usize,
    s: usize,
) -> (HashSet<(usize, usize)>, HashSet<usize>, u64) {
    let mut out: Vec<Vec<usize>> = vec![vec![]; n];
    for &(x, z) in edges {
        out[x].push(z);
    }
    let mut magic: HashSet<usize> = HashSet::from([s]);
    let (mut stack, mut work) = (vec![s], 0u64);
    while let Some(x) = stack.pop() {
        for &z in &out[x] {
            work += 1;
            if magic.insert(z) {
                stack.push(z);
            }
        }
    }
    let (anc, w) = ancestors(edges, n, &|x| magic.contains(&x));
    (anc, magic, work + w)
}

/// Oracle: nodes reachable from `s` by one or more edges (plain DFS, shares no code with the Datalog evaluation).
pub(crate) fn reach_oracle(edges: &[(usize, usize)], n: usize, s: usize) -> HashSet<usize> {
    let mut seen = vec![false; n];
    let mut stack: Vec<usize> = edges.iter().filter(|e| e.0 == s).map(|e| e.1).collect();
    while let Some(x) = stack.pop() {
        if !std::mem::replace(&mut seen[x], true) {
            stack.extend(edges.iter().filter(|e| e.0 == x).map(|e| e.1));
        }
    }
    (0..n).filter(|&x| seen[x]).collect()
}

/// Correlated/aggregate-view form: `SELECT d.k, (SELECT COUNT(*) FROM E WHERE E.d = d.k) FROM D d WHERE d.region = r`.
/// Full: group the whole of E, then look up each selected dept (missing group -> 0, the COUNT bug). Magic: only count E rows of the selected depts (E.d is indexed).
pub(crate) fn dept_counts(db: &Db, region: i64, use_magic: bool) -> (Vec<(i64, i64)>, u64) {
    let selected: Vec<i64> =
        db.d.iter()
            .filter(|r| r[1] == region)
            .map(|r| r[0])
            .collect();
    let mut groups: HashMap<i64, i64> = HashMap::new();
    let mut work = 0u64;
    if use_magic {
        let magic: HashSet<i64> = selected.iter().copied().collect(); // the magic set of relevant group keys
        for r in db.e.iter().filter(|r| magic.contains(&r[1])) {
            *groups.entry(r[1]).or_default() += 1;
            work += 1; // an index on E.d would touch only these rows
        }
    } else {
        for r in &db.e {
            *groups.entry(r[1]).or_default() += 1;
            work += 1;
        }
    }
    let mut out: Vec<(i64, i64)> = selected
        .iter()
        .map(|k| (*k, groups.get(k).copied().unwrap_or(0)))
        .collect();
    out.sort();
    (out, work)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_magic_set_is_what_the_source_reaches() {
        // 0 -> 1 -> 2, and a separate cycle 3 <-> 4.
        let edges = [(0, 1), (1, 2), (3, 4), (4, 3)];
        let (anc, magic, _) = magic_ancestors(&edges, 5, 1);
        assert_eq!(magic, HashSet::from([1, 2]));
        assert_eq!(anc, HashSet::from([(1, 2)]));
        assert_eq!(
            reach_oracle(&edges, 5, 3),
            HashSet::from([3, 4]),
            "a cycle reaches its own start"
        );
    }

    #[test]
    fn a_selected_department_with_no_employees_counts_zero() {
        let db = Db {
            d: vec![vec![0, 1, 0], vec![1, 1, 0], vec![2, 2, 0]],
            e: vec![vec![0, 0, 0], vec![1, 0, 0], vec![2, 2, 0]],
            p: vec![],
        };
        let (full, wf) = dept_counts(&db, 1, false);
        let (magic, wm) = dept_counts(&db, 1, true);
        assert_eq!(full, vec![(0, 2), (1, 0)]);
        assert_eq!(magic, full);
        assert_eq!((wf, wm), (3, 2));
    }
}
