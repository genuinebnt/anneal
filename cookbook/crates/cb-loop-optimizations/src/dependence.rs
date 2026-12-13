//! Dependence analysis on affine nests: distance vectors from the subscript equations, the GCD test, and the
//! legality of interchange (every dependence stays lexicographically non-negative) and of fusion and fission.

use crate::nests::{Acc, Nest};

#[derive(Debug, PartialEq)]
pub(crate) enum Dep {
    None,
    Unknown,
    Dist([Option<i64>; 2]), // beta - alpha per loop variable; None = unconstrained
}
/// Which iteration pairs make `a` at iteration alpha and `b` at iteration beta touch the same cell?
fn solve(a: &Acc, b: &Acc) -> Dep {
    if a.arr != b.arr {
        return Dep::None;
    }
    let mut d: [Option<i64>; 2] = [None, None];
    for k in 0..2 {
        let (sa, sb) = (a.sub[k], b.sub[k]);
        match (sa.var, sb.var) {
            (None, None) => {
                if sa.off != sb.off {
                    return Dep::None;
                }
            }
            (Some(v), Some(w)) if v == w => {
                let dv = sa.off - sb.off; // alpha_v + oa == beta_v + ob
                match d[v] {
                    None => d[v] = Some(dv),
                    Some(x) if x != dv => return Dep::None,
                    _ => {}
                }
            }
            _ => return Dep::Unknown,
        }
    }
    Dep::Dist(d)
}
#[derive(Debug, PartialEq, Clone, Copy)]
enum Sign {
    Zero,
    Pos,
    Neg,
    Any,
}
fn lex_sign(e: [Option<i64>; 2]) -> Sign {
    for x in e {
        match x {
            Some(0) => continue,
            Some(v) if v > 0 => return Sign::Pos,
            Some(_) => return Sign::Neg,
            None => return Sign::Any,
        }
    }
    Sign::Zero
}
fn in_order(d: [Option<i64>; 2], order: [usize; 2]) -> [Option<i64>; 2] {
    [d[order[0]], d[order[1]]]
}
fn accesses(n: &Nest) -> Vec<(Acc, bool)> {
    n.stmts
        .iter()
        .flat_map(|s| {
            s.reads
                .iter()
                .map(|r| (*r, false))
                .chain(std::iter::once((s.w, true)))
        })
        .collect()
}
pub(crate) fn interchange_legal(n: &Nest) -> bool {
    let acc = accesses(n);
    for (x, xw) in &acc {
        for (y, yw) in &acc {
            if !(*xw || *yw) {
                continue;
            }
            match solve(x, y) {
                Dep::None => {}
                Dep::Unknown => return false,
                Dep::Dist(d) => {
                    let e = in_order(d, n.order);
                    match lex_sign(e) {
                        Sign::Pos => {
                            if !matches!(lex_sign([e[1], e[0]]), Sign::Pos | Sign::Zero) {
                                return false;
                            }
                        }
                        Sign::Any => return false,
                        Sign::Zero | Sign::Neg => {} // Neg is the same dependence seen from the other end
                    }
                }
            }
        }
    }
    true
}
/// True if running all of `a` then all of `b` differs from the fused loop (also the fission test).
pub(crate) fn fusion_prevented(a: &Nest, b: &Nest) -> bool {
    for (x, xw) in accesses(a) {
        for (y, yw) in accesses(b) {
            if !(xw || yw) {
                continue;
            }
            match solve(&x, &y) {
                Dep::None => {}
                Dep::Unknown => return true,
                Dep::Dist(d) => {
                    if matches!(lex_sign(in_order(d, a.order)), Sign::Neg | Sign::Any) {
                        return true;
                    }
                }
            }
        }
    }
    false
}
fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}
/// A[a1*x + c1] vs A[a2*y + c2]: integer solutions exist only if gcd(a1, a2) divides c2 - c1.
pub(crate) fn gcd_independent(a1: i64, c1: i64, a2: i64, c2: i64) -> bool {
    let g = gcd(a1, a2);
    if g == 0 { c1 != c2 } else { (c2 - c1) % g != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nests::{AStmt, Sub};

    fn acc(di: i64, dj: i64) -> Acc {
        Acc {
            arr: 0,
            sub: [
                Sub {
                    var: Some(0),
                    off: di,
                },
                Sub {
                    var: Some(1),
                    off: dj,
                },
            ],
        }
    }

    fn nest(w: Acc, r: Acc) -> Nest {
        Nest {
            order: [0, 1],
            stmts: vec![AStmt {
                w,
                reads: vec![r],
                k: 0,
            }],
        }
    }

    #[test]
    fn the_distance_is_the_difference_of_the_offsets() {
        assert_eq!(
            solve(&acc(0, 0), &acc(-1, 1)),
            Dep::Dist([Some(1), Some(-1)])
        );
        let other = Acc {
            arr: 1,
            ..acc(0, 0)
        };
        assert_eq!(solve(&acc(0, 0), &other), Dep::None);
    }

    #[test]
    fn interchange_is_refused_when_a_distance_would_turn_negative() {
        assert!(
            !interchange_legal(&nest(acc(0, 0), acc(-1, 1))),
            "(1,-1) would become (-1,1)"
        );
        assert!(
            interchange_legal(&nest(acc(0, 0), acc(-1, -1))),
            "(1,1) stays (1,1)"
        );
    }

    #[test]
    fn the_gcd_test_proves_even_and_odd_cells_apart() {
        assert!(gcd_independent(2, 0, 2, 1));
        assert!(!gcd_independent(2, 0, 4, 2));
    }
}
