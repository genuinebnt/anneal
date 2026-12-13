//! Section 4 of the report: the zones domain keeps the facts intervals lose, and its closure equals brute force.

use std::fmt::Write as _;

use crate::checks::generate::Rng;
use crate::dbm::{Dbm, INF};
use crate::domains::{Dom, Itv};
use crate::lang::Op;

/// What zones know that intervals forget, on a copy and on a loop. Returns the report's two lines.
pub fn zones() -> String {
    let mut out = String::new();
    // x in [0,10]; y = x; z = y - x. Intervals: z in [-10,10]. Zones: z - 0 <= 0 and 0 - z <= 0 (z is exactly 0).
    let (x, y) = (1, 2);
    let mut d = Dbm::new(3);
    d.add(x, 0, 10);
    d.add(0, x, 0);
    d.assign_var(y, x, 0);
    // intervals forget that y and x move together; the zone keeps both y - x <= 0 and x - y <= 0:
    let (ylo, yhi) = d.bounds(y);
    let itv = Itv::binop(Op::Sub, &Itv::R(ylo, yhi), &Itv::R(0, 10)).0;
    let rel = d.m[y][x].max(d.m[x][y]);
    writeln!(
        out,
        "  y = x with x in [0,10]: interval y - x = {itv:?}; zones know y - x <= {} and x - y <= {} (exactly 0)",
        d.m[y][x], d.m[x][y]
    )
    .unwrap();
    assert_eq!(itv, Itv::R(-10, 10));
    assert_eq!(rel, 0);

    // while (i < n) i = i + 1  with n in [0,100]; i starts at 0. Variables: 0 zero, 1 = i, 2 = n.
    let (i, n) = (1, 2);
    let mut init = Dbm::new(3);
    init.add(n, 0, 100);
    init.add(0, n, 0);
    init.assign_const(i, 0);
    assert!(init.close()); // the first widening operand must be closed; later ones are widening results and must NOT be
    let mut inv = init.clone();
    let mut iters = 0;
    loop {
        let mut body = inv.clone();
        body.add(i, n, -1); // guard i < n  (i - n <= -1)
        if !body.close() {
            break;
        }
        body.assign_var(i, i, 1);
        let next = inv.widen(&init.join(&body));
        iters += 1;
        if next == inv {
            break;
        }
        inv = next;
    }
    let mut exit = inv.clone();
    exit.add(n, i, 0); // exit guard i >= n  (n - i <= 0)
    assert!(exit.close());
    let (ilo, ihi) = exit.bounds(i);
    writeln!(
        out,
        "  loop `while (i < n) i = i + 1`, n in [0,100]: zones converge in {iters} widening steps; at exit i - n <= {} and n - i <= {} (i == n), so i in [{ilo},{ihi}]",
        exit.m[i][n], exit.m[n][i]
    )
    .unwrap();
    assert_eq!((exit.m[i][n], exit.m[n][i]), (0, 0));
    assert_eq!((ilo, ihi), (0, 100));
    out
}

/// Closure is exact for integer difference constraints: compare with brute force over a small box.
/// Returns (satisfiable, unsatisfiable) constraint sets checked.
pub fn zones_closure(rng: &mut Rng) -> (usize, usize) {
    let (mut sat_cases, mut unsat_cases) = (0, 0);
    for _ in 0..600 {
        let mut d = Dbm::new(4);
        for v in 1..4 {
            d.add(v, 0, 4);
            d.add(0, v, 4); // box [-4,4]
        }
        let mut cons = vec![];
        for _ in 0..rng.range(1, 7) {
            let (i, j) = (rng.below(4) as usize, rng.below(4) as usize);
            if i != j {
                let c = rng.range(-4, 4);
                d.add(i, j, c);
                cons.push((i, j, c));
            }
        }
        let feasible = d.clone().close();
        let mut best = vec![vec![i64::MIN; 4]; 4];
        let mut any = false;
        for a in -4..=4i64 {
            for b in -4..=4i64 {
                for c in -4..=4i64 {
                    let x = [0, a, b, c];
                    if d.m.iter().enumerate().all(|(i, r)| {
                        r.iter()
                            .enumerate()
                            .all(|(j, c)| *c >= INF || x[i] - x[j] <= *c)
                    }) {
                        any = true;
                        for i in 0..4 {
                            for j in 0..4 {
                                best[i][j] = best[i][j].max(x[i] - x[j]);
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(
            feasible, any,
            "closure feasibility disagrees with brute force for {cons:?}"
        );
        if feasible {
            let mut cl = d.clone();
            cl.close();
            assert_eq!(
                cl.m, best,
                "closed DBM must equal the exact implied bounds for {cons:?}"
            );
            sat_cases += 1;
        } else {
            unsat_cases += 1;
        }
    }
    (sat_cases, unsat_cases)
}
