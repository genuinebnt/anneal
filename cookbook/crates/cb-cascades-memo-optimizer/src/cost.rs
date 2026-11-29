//! The cost model, shared by the memo search and the brute force so the two can be compared exactly.

use crate::query::{Query, bits};

pub(crate) fn sort(n: f64) -> f64 {
    0.05 * n * (n + 2.0).log2() // the ENFORCER's price
}
pub(crate) fn seq_scan(q: &Query, t: usize) -> f64 {
    q.nrows[t] // filters on a scan are evaluated for free while reading
}
/// range scan when a filter hits the indexed column 0, else a (slightly dearer) full ordered scan
pub(crate) fn index_scan(q: &Query, t: usize, fm: u32) -> f64 {
    let n = q.nrows[t];
    match bits(fm)
        .map(|i| &q.filters[i])
        .find(|f| f.t == t && f.col == 0)
    {
        Some(f) => (n + 2.0).log2() + 3.0 * n * f.sel,
        None => 1.2 * n,
    }
}
pub(crate) fn filter(input_rows: f64) -> f64 {
    0.1 * input_rows
}
pub(crate) fn hash_join(probe: f64, build: f64, out: f64) -> f64 {
    1.0 * probe + 1.5 * build + 0.1 * out
}
pub(crate) fn nested_loop(l: f64, r: f64, out: f64) -> f64 {
    0.02 * l * r + 0.1 * out
}
pub(crate) fn merge_join(l: f64, r: f64, out: f64) -> f64 {
    0.5 * (l + r) + 0.1 * out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_on_the_index_beats_a_full_scan_and_sorting_is_superlinear() {
        let q = Query::new(
            vec![10_000.0],
            vec![[1000, 10, 10]],
            &[],
            &[(0, 0, 0, 9)],
            None,
        );
        assert!(index_scan(&q, 0, 1) < seq_scan(&q, 0));
        assert!(
            index_scan(&q, 0, 0) > seq_scan(&q, 0),
            "a full ordered scan costs a little more"
        );
        assert!(sort(2000.0) > 2.0 * sort(1000.0));
    }
}
