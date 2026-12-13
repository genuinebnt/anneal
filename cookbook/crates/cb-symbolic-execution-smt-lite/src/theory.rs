//! The theory solver: does a conjunction of atoms have an integer solution inside a finite box? Bounds
//! propagation to a fixpoint, then bisection of the narrowest domain. Complete, because the box is finite.

pub(crate) type Con = (Vec<(usize, i64)>, i64); // sum(c*x) + k <= 0

pub(crate) fn negate_con(c: &Con) -> Con {
    (c.0.iter().map(|&(v, a)| (v, -a)).collect(), -c.1 + 1)
}
fn fdiv(p: i64, q: i64) -> i64 {
    let d = p / q;
    if p % q != 0 && ((p < 0) != (q < 0)) {
        d - 1
    } else {
        d
    }
}
fn cdiv(p: i64, q: i64) -> i64 {
    -fdiv(-p, q)
}

/// Bounds propagation to a fixpoint. For `sum a_i x_i + k <= 0`, a_i * x_i <= -(k + sum of the minima of the others).
fn propagate(cons: &[Con], lo: &mut [i64], hi: &mut [i64]) -> bool {
    loop {
        let mut changed = false;
        for (t, k) in cons {
            let contrib = |v: usize, a: i64, lo: &[i64], hi: &[i64]| {
                if a > 0 { a * lo[v] } else { a * hi[v] }
            };
            let mn: i64 = *k + t.iter().map(|&(v, a)| contrib(v, a, lo, hi)).sum::<i64>();
            if mn > 0 {
                return false;
            }
            for &(v, a) in t {
                let r = -(mn - contrib(v, a, lo, hi)); // a * x_v <= r
                if a > 0 {
                    let nh = fdiv(r, a);
                    if nh < hi[v] {
                        hi[v] = nh;
                        changed = true;
                    }
                } else {
                    let nl = cdiv(r, a);
                    if nl > lo[v] {
                        lo[v] = nl;
                        changed = true;
                    }
                }
                if lo[v] > hi[v] {
                    return false;
                }
            }
        }
        if !changed {
            return true;
        }
    }
}

/// Complete over a finite box: propagate, then bisect the narrowest undecided domain.
pub(crate) fn theory_search(
    cons: &[Con],
    lo: &mut Vec<i64>,
    hi: &mut Vec<i64>,
) -> Option<Vec<i64>> {
    if !propagate(cons, lo, hi) {
        return None;
    }
    let pick = (0..lo.len())
        .filter(|&v| lo[v] < hi[v])
        .min_by_key(|&v| hi[v] - lo[v]);
    let Some(v) = pick else {
        return Some(lo.clone());
    }; // every domain is a point and propagation verified all constraints
    let mid = lo[v] + (hi[v] - lo[v]) / 2;
    let (mut l2, mut h2) = (lo.clone(), hi.clone());
    h2[v] = mid;
    if let Some(m) = theory_search(cons, &mut l2, &mut h2) {
        return Some(m);
    }
    lo[v] = mid + 1;
    theory_search(cons, lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn division_rounds_toward_the_right_infinity() {
        assert_eq!((fdiv(7, 2), fdiv(-7, 2), fdiv(7, -2)), (3, -4, -4));
        assert_eq!((cdiv(7, 2), cdiv(-7, 2), cdiv(7, -2)), (4, -3, -3));
    }

    #[test]
    fn the_box_decides_integer_feasibility() {
        // x + y = 5, as two atoms: x + y - 5 <= 0 and -x - y + 5 <= 0
        let cons: Vec<Con> = vec![(vec![(0, 1), (1, 1)], -5), (vec![(0, -1), (1, -1)], 5)];
        let (mut lo, mut hi) = (vec![0, 0], vec![2, 2]);
        assert_eq!(theory_search(&cons, &mut lo, &mut hi), None, "2 + 2 < 5");
        let (mut lo, mut hi) = (vec![0, 0], vec![3, 3]);
        let m = theory_search(&cons, &mut lo, &mut hi).unwrap();
        assert_eq!(m[0] + m[1], 5);
    }

    #[test]
    fn a_constraint_and_its_negation_never_both_hold() {
        // 2x - 3 <= 0 (x <= 1) and its negation -2x + 4 <= 0 (x >= 2)
        let c: Con = (vec![(0, 2)], -3);
        let cons = vec![c.clone(), negate_con(&c)];
        assert_eq!(theory_search(&cons, &mut vec![-9], &mut vec![9]), None);
    }
}
