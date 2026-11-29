//! Section 1 of the report: the Galois connection on small examples, the reduced product, and LOCAL soundness of
//! every abstract operation on random finite sets. Also the fuel regression of the concrete interpreter.

use std::fmt::Write as _;

use crate::checks::generate::Rng;
use crate::concrete::{Conc, concrete_op};
use crate::domains::{Dom, Itv, Par, Prod, Sign};
use crate::lang::{B, Cmp, I32MAX, NV, Op, Stmt, cond, num};

/// The Galois connection on three small sets, and the reduction of Interval x Parity. Returns the report's two lines.
pub fn galois() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "  alpha({{1,2,5}}) = {:?}, alpha({{-3,4}}) = {:?} (sign mask), alpha({{2,4,10}}) = {:?} (parity mask)",
        [1, 2, 5]
            .iter()
            .fold(Itv::Bot, |a, k| a.join(&Itv::constant(*k))),
        [-3, 4]
            .iter()
            .fold(Sign::bot(), |a, k| a.join(&Sign::constant(*k))),
        [2, 4, 10]
            .iter()
            .fold(Par::bot(), |a, k| a.join(&Par::constant(*k)))
    )
    .unwrap();
    // gamma(alpha(S)) is bigger than S: that is the precision loss; alpha(gamma(a)) = a for these domains (a Galois INSERTION)
    let a = Itv::R(1, 5);
    let g: Vec<i64> = (-10..=10).filter(|v| a.contains(*v)).collect();
    let back = g.iter().fold(Itv::Bot, |x, k| x.join(&Itv::constant(*k)));
    assert_eq!(back, a);
    let r = Prod::range(1, 6).meet(&Prod(Itv::top(), Par(1)));
    writeln!(
        out,
        "  reduced product: [1,6] meet even = {r:?}  (interval tightened to [2,6]); singleton [4,4] with parity top gets parity {:?}",
        Prod(Itv::R(4, 4), Par::top()).reduce().1
    )
    .unwrap();
    assert_eq!(r.0, Itv::R(2, 6));
    assert_eq!(Prod(Itv::R(4, 4), Par::top()).reduce().1, Par(1));
    out
}

/// Local soundness of every abstract operation on random finite sets (this is the Galois-connection obligation).
fn check_ops<D: Dom>(rng: &mut Rng) -> usize {
    let mut pairs = 0;
    let alpha = |s: &[i64]| s.iter().fold(D::bot(), |a, k| a.join(&D::constant(*k)));
    for _ in 0..3000 {
        let mk = |rng: &mut Rng| -> Vec<i64> {
            let big = rng.chance(15);
            (0..1 + rng.below(4))
                .map(|_| {
                    if big {
                        rng.range(I32MAX - 20, I32MAX) * [1, -1][rng.below(2) as usize]
                    } else {
                        rng.range(-12, 12)
                    }
                })
                .collect()
        };
        let (sa, sb) = (mk(rng), mk(rng));
        let (a, b) = (alpha(&sa), alpha(&sb));
        assert!(
            sa.iter().all(|k| a.contains(*k)) && sb.iter().all(|k| b.contains(*k)),
            "{}: S not inside gamma(alpha(S))",
            D::name()
        );
        for op in [Op::Add, Op::Sub, Op::Mul, Op::Div] {
            let (r, ovf) = D::binop(op, &a, &b);
            for x in &sa {
                for y in &sb {
                    let (v, o, _dz) = concrete_op(op, *x, *y);
                    assert!(
                        r.contains(v),
                        "{}: {op:?}({x},{y}) = {v} not in {r:?} (from {a:?}, {b:?})",
                        D::name()
                    );
                    assert!(
                        !o || ovf,
                        "{}: {op:?}({x},{y}) overflowed but flag is false",
                        D::name()
                    );
                }
            }
        }
        // guards: assume must keep every pair that satisfies the comparison
        for c in [Cmp::Lt, Cmp::Le, Cmp::Gt, Cmp::Ge, Cmp::Eq, Cmp::Ne] {
            let (a2, b2) = D::assume(c, &a, &b);
            for x in &sa {
                for y in &sb {
                    if c.holds(*x, *y) {
                        assert!(
                            a2.contains(*x) && b2.contains(*y),
                            "{}: assume {c:?} dropped ({x},{y})",
                            D::name()
                        );
                    }
                }
            }
        }
        // widening is an upper bound of join
        assert!(a.join(&b).leq(&a.widen(&b, &[0, 10])));
        pairs += 1;
    }
    pairs
}

/// Local soundness of all four domains, in the report's order. Returns the number of random set pairs per domain.
pub fn local_soundness(rng: &mut Rng) -> usize {
    let pairs = [
        check_ops::<Itv>(rng),
        check_ops::<Sign>(rng),
        check_ops::<Par>(rng),
        check_ops::<Prod>(rng),
    ];
    assert!(pairs.iter().all(|p| *p == pairs[0]));
    pairs[0]
}

/// A diverging loop must stop for EVERY fuel budget, including those where the body consumes exactly the last unit.
/// Returns the number of fuel budgets tried.
pub fn fuel_regression() -> usize {
    let mut budgets = 0;
    let mut b = B::default();
    let body = vec![b.assign(2, num(1))];
    let diverge = [Stmt::While(cond(Cmp::Lt, num(0), num(1)), body)];
    for fuel in 0..20 {
        let mut c = Conc::new([0; NV], fuel);
        assert!(!c.exec(&diverge), "a diverging loop cannot finish");
        assert_eq!(c.fuel, 0);
        budgets += 1;
    }
    budgets
}
