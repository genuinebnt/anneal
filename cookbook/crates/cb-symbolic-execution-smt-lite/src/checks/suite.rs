//! Check (b), (c) and (e) on a hand-written suite of 12 buggy and 6 safe programs: every engine finds exactly the
//! assertions brute force can break, every counterexample replays, and the path sets agree.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::checks::replay;
use crate::concolic::dart;
use crate::concrete::brute_force_failures;
use crate::lang::{
    Program, Stmt, add, asg, assert_, cand, eq, ge, gt, iff, k, leq, lt, mul, ne, prog, sub, v,
};
use crate::symbolic::Engine;

/// Inputs x=v(0), y=v(1), z=v(2); locals follow.
pub(crate) fn suite() -> Vec<(Program, bool)> {
    let b3 = [(-8, 8), (-8, 8), (-8, 8)];
    let (x, y, z) = (|| v(0), || v(1), || v(2));
    let buggy = vec![
        prog(
            "off_by_one",
            1,
            &b3,
            vec![
                iff(
                    leq(x(), k(5)),
                    vec![asg(3, add(x(), k(1)))],
                    vec![asg(3, x())],
                ),
                assert_(0, gt(v(3), x())),
            ],
        ),
        prog(
            "magic_value",
            0,
            &b3,
            vec![assert_(0, ne(mul(2, x()), k(14)))],
        ),
        prog(
            "nested_eq",
            0,
            &b3,
            vec![iff(
                gt(x(), k(0)),
                vec![iff(
                    gt(y(), x()),
                    vec![assert_(0, ne(z(), add(x(), y())))],
                    vec![],
                )],
                vec![],
            )],
        ),
        prog(
            "wrong_min",
            1,
            &b3,
            vec![
                iff(lt(x(), y()), vec![asg(3, y())], vec![asg(3, x())]),
                assert_(0, leq(v(3), x())),
                assert_(1, leq(v(3), y())),
            ],
        ),
        prog(
            "loop_sum",
            2,
            &b3,
            vec![
                Stmt::While(
                    lt(v(4), x()),
                    vec![asg(3, add(v(3), v(4))), asg(4, add(v(4), k(1)))],
                ),
                assert_(0, ne(v(3), k(10))),
            ],
        ),
        prog(
            "linear_eq",
            0,
            &b3,
            vec![assert_(0, ne(add(mul(3, x()), mul(2, y())), k(7)))],
        ),
        prog(
            "assume_gap",
            1,
            &b3,
            vec![
                Stmt::Assume(gt(x(), y())),
                asg(3, sub(x(), y())),
                assert_(0, gt(v(3), k(1))),
            ],
        ),
        prog(
            "clamp_bug",
            0,
            &b3,
            vec![
                iff(gt(x(), k(5)), vec![asg(0, k(5))], vec![]),
                iff(lt(x(), k(-5)), vec![asg(0, k(-5))], vec![]),
                assert_(0, lt(x(), k(5))),
            ],
        ),
        prog(
            "two_asserts",
            1,
            &b3,
            vec![
                iff(
                    gt(x(), y()),
                    vec![asg(3, sub(x(), y()))],
                    vec![asg(3, sub(y(), x()))],
                ),
                assert_(0, ge(v(3), k(0))),
                assert_(1, ne(v(3), k(3))),
            ],
        ),
        prog(
            "countdown",
            2,
            &b3,
            vec![
                asg(3, x()),
                Stmt::While(
                    gt(v(3), k(0)),
                    vec![asg(3, sub(v(3), k(2))), asg(4, add(v(4), k(1)))],
                ),
                assert_(0, ne(v(4), k(3))),
            ],
        ),
        prog(
            "wrap_sim",
            1,
            &b3,
            vec![
                iff(
                    gt(add(x(), y()), k(12)),
                    vec![asg(3, sub(add(x(), y()), k(16)))],
                    vec![asg(3, add(x(), y()))],
                ),
                assert_(0, ge(v(3), k(-8))),
            ],
        ),
        prog(
            "deep_sum",
            0,
            &b3,
            vec![iff(
                gt(x(), k(0)),
                vec![iff(
                    gt(y(), k(0)),
                    vec![iff(
                        gt(z(), k(0)),
                        vec![assert_(0, ne(add(add(x(), y()), z()), k(12)))],
                        vec![],
                    )],
                    vec![],
                )],
                vec![],
            )],
        ),
    ];
    let safe = vec![
        prog(
            "abs_nonneg",
            1,
            &b3,
            vec![
                iff(
                    lt(x(), k(0)),
                    vec![asg(3, sub(k(0), x()))],
                    vec![asg(3, x())],
                ),
                assert_(0, ge(v(3), k(0))),
            ],
        ),
        prog(
            "max_ge",
            1,
            &b3,
            vec![
                iff(gt(x(), y()), vec![asg(3, x())], vec![asg(3, y())]),
                assert_(0, ge(v(3), x())),
                assert_(1, ge(v(3), y())),
            ],
        ),
        prog(
            "clamp_ok",
            0,
            &b3,
            vec![
                iff(gt(x(), k(5)), vec![asg(0, k(5))], vec![]),
                assert_(0, leq(x(), k(5))),
            ],
        ),
        prog(
            "swap",
            3,
            &b3,
            vec![
                asg(3, x()),
                asg(4, y()),
                asg(5, x()),
                asg(0, y()),
                asg(1, v(5)),
                assert_(0, cand(eq(x(), v(4)), eq(y(), v(3)))),
            ],
        ),
        prog(
            "loop_const",
            2,
            &b3,
            vec![
                Stmt::While(
                    lt(v(4), k(4)),
                    vec![asg(3, add(v(3), x())), asg(4, add(v(4), k(1)))],
                ),
                assert_(0, eq(v(3), mul(4, x()))),
            ],
        ),
        prog(
            "assume_sum",
            0,
            &b3,
            vec![
                Stmt::Assume(ge(x(), k(0))),
                Stmt::Assume(ge(y(), k(0))),
                assert_(0, ge(add(x(), y()), x())),
            ],
        ),
    ];
    buggy
        .into_iter()
        .map(|p| (p, true))
        .chain(safe.into_iter().map(|p| (p, false)))
        .collect()
}

pub fn test_suite() -> String {
    let mut report = String::new();
    writeln!(report,
        "suite (loop bound 12): program | can fail | fork: paths/forks/queries | merge: states/queries | concolic runs"
    ).unwrap();
    let mut found_in_buggy = 0;
    for (p, is_buggy) in suite() {
        let truth = brute_force_failures(&p);
        assert_eq!(
            !truth.is_empty(),
            is_buggy,
            "{}: suite labelling is wrong",
            p.name
        );

        let mut fork = Engine::new(&p, false, 12);
        fork.run();
        let mut merged = Engine::new(&p, true, 12);
        merged.run();
        let fork_found: BTreeSet<usize> = fork.bugs.keys().copied().collect();
        let merge_found: BTreeSet<usize> = merged.bugs.keys().copied().collect();
        assert_eq!(
            fork_found, truth,
            "{}: fork-mode symbolic execution",
            p.name
        );
        assert_eq!(
            merge_found, truth,
            "{}: merge-mode symbolic execution",
            p.name
        );
        assert_eq!(
            fork.bound_hits, 0,
            "{}: loop bound too small for a proof",
            p.name
        );
        replay(&p, &fork.bugs);
        replay(&p, &merged.bugs);

        let start: Vec<i64> = p.bounds.iter().map(|b| (b.0 + b.1) / 2).collect();
        let d = dart(&p, 12, start);
        let dart_found: BTreeSet<usize> = d.bugs.keys().copied().collect();
        assert_eq!(dart_found, truth, "{}: concolic driver", p.name);
        replay(&p, &d.bugs);
        assert_eq!(
            d.paths, fork.paths,
            "{}: concolic and symbolic path sets differ",
            p.name
        );

        if is_buggy {
            found_in_buggy += 1;
        }
        writeln!(
            report,
            "  {:<12} {:<8} | {:>3} paths {:>3} forks {:>4} q | {:>2} merges {:>4} q | {:>3} runs",
            p.name,
            format!("{:?}", truth),
            fork.paths.len(),
            fork.forks,
            fork.stats.queries,
            merged.merges,
            merged.stats.queries,
            d.runs
        )
        .unwrap();
    }
    assert_eq!(found_in_buggy, 12);
    writeln!(report,
        "  all 12 buggy programs: every failing assertion found by all three engines and replayed; 6 safe programs: no report, 0 bound hits (proved over the whole input box)"
    ).unwrap();
    report
}
