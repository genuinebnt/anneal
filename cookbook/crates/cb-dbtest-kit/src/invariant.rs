//! Invariants that are the same in every database: they are the cheapest tests to write and catch the most.

/// strictly ascending: a B-tree node, an SST, a posting list, a sorted run
pub fn strictly_sorted<T: Ord + std::fmt::Debug>(xs: &[T]) -> Result<(), String> {
    for w in xs.windows(2) {
        if w[0] >= w[1] {
            return Err(format!("not strictly sorted: {:?} then {:?}", w[0], w[1]));
        }
    }
    Ok(())
}

/// the same multiset, order ignored: a sort, a rebalance, a compaction, a recovery must not lose or invent rows
pub fn same_multiset<T: Ord + Clone + std::fmt::Debug>(a: &[T], b: &[T]) -> Result<(), String> {
    let (mut a, mut b) = (a.to_vec(), b.to_vec());
    a.sort();
    b.sort();
    if a == b { Ok(()) } else { Err(format!("multisets differ: {} vs {} items", a.len(), b.len())) }
}

/// a quantity conserved by every operation: money in a bank, pages in (free + used), rows before and after
pub fn conserved(label: &str, before: i64, after: i64) -> Result<(), String> {
    if before == after { Ok(()) } else { Err(format!("{label} not conserved: {before} then {after}")) }
}

/// a result is an acceptable approximation: a cardinality estimate within a q-error bound
pub fn q_error(est: f64, actual: f64) -> f64 {
    let (e, a) = (est.max(1.0), actual.max(1.0));
    (e / a).max(a / e)
}
