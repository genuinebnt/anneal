//! Part 3 checked: the GCD test against brute force, interchange and fusion verdicts against a concrete evaluator
//! (with witnesses for the refusals), and the cache misses interchange saves.

use std::fmt::Write as _;

use crate::checks::generate::{Rng, rand_mem, rand_stmt};
use crate::dependence::{fusion_prevented, gcd_independent, interchange_legal};
use crate::nests::{AStmt, Acc, Nest, Sub, eval_nest, misses, trace};

fn brute_dependent(a1: i64, c1: i64, a2: i64, c2: i64, trip: i64) -> bool {
    (0..trip).any(|x| (0..trip).any(|y| a1 * x + c1 == a2 * y + c2))
}

/// Part 3: the GCD test, interchange and fusion verdicts, the locality demo and a skewed dependence.
pub fn verify_nests() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "-- affine nests: dependence tests vs concrete evaluation"
    )
    .unwrap();
    let size = 5;
    let mut r = Rng::new(0xAFF1);
    // GCD test soundness against brute force
    let (mut indep, mut maybe_but_none) = (0, 0);
    for _ in 0..4000 {
        let (a1, a2) = (r.range(-3, 4), r.range(-3, 4));
        let (c1, c2) = (r.range(-6, 6), r.range(-6, 6));
        let dep = brute_dependent(a1, c1, a2, c2, 12);
        if gcd_independent(a1, c1, a2, c2) {
            indep += 1;
            assert!(
                !dep,
                "GCD test claimed independence of A[{a1}x+{c1}] / A[{a2}y+{c2}] but a collision exists"
            );
        } else if !dep {
            maybe_but_none += 1; // GCD is conservative: ignores the loop bounds
        }
    }
    writeln!(out, "   GCD test: {indep} proven independent, never wrong; {maybe_but_none} 'maybe' answers that bounds would have refuted").unwrap();
    assert!(gcd_independent(2, 0, 2, 1) && !gcd_independent(2, 0, 4, 2));

    // interchange
    let (mut legal, mut illegal, mut witnessed) = (0, 0, 0);
    for _ in 0..1500 {
        let n = Nest {
            order: [0, 1],
            stmts: (0..1 + r.below(2))
                .map(|_| rand_stmt(&mut r, size))
                .collect(),
        };
        let sw = Nest {
            order: [1, 0],
            ..n.clone()
        };
        let (mut m1, mut m2) = (rand_mem(&mut r, size), vec![]);
        m2.clone_from(&m1);
        eval_nest(&n, &mut m1, size);
        eval_nest(&sw, &mut m2, size);
        if interchange_legal(&n) {
            legal += 1;
            assert_eq!(
                m1, m2,
                "interchange declared legal but results differ: {n:?}"
            );
        } else {
            illegal += 1;
            witnessed += (m1 != m2) as usize;
        }
    }
    writeln!(out, "   interchange: {legal} legal (all verified equal), {illegal} refused ({witnessed} of them really change results)").unwrap();
    assert!(legal > 100 && witnessed > 20);

    // fusion
    let (mut ok, mut blocked, mut wit) = (0, 0, 0);
    for _ in 0..1500 {
        let a = Nest {
            order: [0, 1],
            stmts: vec![rand_stmt(&mut r, size)],
        };
        let b = Nest {
            order: [0, 1],
            stmts: vec![rand_stmt(&mut r, size)],
        };
        let fused = Nest {
            order: [0, 1],
            stmts: vec![a.stmts[0].clone(), b.stmts[0].clone()],
        };
        let mut m1 = rand_mem(&mut r, size);
        let mut m2 = m1.clone();
        eval_nest(&a, &mut m1, size);
        eval_nest(&b, &mut m1, size);
        eval_nest(&fused, &mut m2, size);
        if !fusion_prevented(&a, &b) {
            ok += 1;
            assert_eq!(m1, m2, "fusion declared legal but results differ");
        } else {
            blocked += 1;
            wit += (m1 != m2) as usize;
        }
    }
    writeln!(out, "   fusion/fission: {ok} legal (all verified equal), {blocked} prevented ({wit} witnessed); the fission test is the same function").unwrap();
    assert!(ok > 50 && wit > 20);

    // locality demo: A[j][i] = A[j][i] + 1 walks a column per inner iteration
    let col = |arr| Acc {
        arr,
        sub: [
            Sub {
                var: Some(1),
                off: 0,
            },
            Sub {
                var: Some(0),
                off: 0,
            },
        ],
    };
    let nest = Nest {
        order: [0, 1],
        stmts: vec![AStmt {
            w: col(0),
            reads: vec![col(0)],
            k: 1,
        }],
    };
    let swapped = Nest {
        order: [1, 0],
        ..nest.clone()
    };
    assert!(interchange_legal(&nest));
    let (before, after) = (
        misses(&trace(&nest, 64), 32),
        misses(&trace(&swapped, 64), 32),
    );
    writeln!(out, "   locality: A[j][i] += 1 on 64x64 (LRU cache of 32 lines x 8 cells): {before} misses -> {after} after interchange").unwrap();
    assert!(after * 4 < before);
    // loop-carried flow dependence A[i][j] = A[i-1][j+1] has distance (1,-1): interchange would make it (-1,1)
    let acc = |di, dj| Acc {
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
    };
    let skew = Nest {
        order: [0, 1],
        stmts: vec![AStmt {
            w: acc(0, 0),
            reads: vec![acc(-1, 1)],
            k: 0,
        }],
    };
    writeln!(
        out,
        "   A[i][j] = A[i-1][j+1] interchange legal? {} (distance (1,-1) would become (-1,1))",
        interchange_legal(&skew)
    )
    .unwrap();
    assert!(!interchange_legal(&skew));
    out
}
