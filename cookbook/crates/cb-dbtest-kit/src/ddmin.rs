//! Delta debugging (Zeller 2002): shrink a failing input to one from which you cannot remove any chunk.

/// `fails` must return true for the input you pass. The result still fails and is 1-minimal for chunks of size 1:
/// removing any single element makes the failure disappear.
pub fn ddmin<T: Clone>(input: &[T], mut fails: impl FnMut(&[T]) -> bool) -> Vec<T> {
    assert!(fails(input), "ddmin needs an input that fails");
    let mut cur = input.to_vec();
    let mut n = 2usize; // number of chunks
    while cur.len() >= 2 {
        let chunk = cur.len().div_ceil(n);
        let mut reduced = false;
        let mut start = 0;
        while start < cur.len() {
            let end = (start + chunk).min(cur.len());
            let mut cand = cur[..start].to_vec();
            cand.extend_from_slice(&cur[end..]);
            if !cand.is_empty() && fails(&cand) {
                cur = cand; // a complement still fails: drop the chunk and keep the granularity
                n = (n - 1).max(2);
                reduced = true;
                break;
            }
            start = end;
        }
        if !reduced {
            if n >= cur.len() {
                break;
            }
            n = (n * 2).min(cur.len());
        }
    }
    // a final pass for single elements, in case the loop above ended on a coarse chunk
    let mut i = 0;
    while i < cur.len() && cur.len() > 1 {
        let mut cand = cur.clone();
        cand.remove(i);
        if fails(&cand) {
            cur = cand;
        } else {
            i += 1;
        }
    }
    cur
}
