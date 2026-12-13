//! Parts 2 and 3 of the report. The battery: on random CFGs, every analysis is monotone, all worklist orders agree
//! on a fixpoint, and the fixpoint is sound against concrete traces; a buggy liveness must be caught. Then ladder CFGs
//! show how much the worklist order costs at scale.

use std::fmt::Write as _;

use crate::analyses::{AvailExprs, ConstProp, ExprInfo, Liveness, ReachingDefs, Sign, VeryBusy};
use crate::checks::generate::{ladder, random_cfg};
use crate::checks::soundness::{
    Trace, check_avail, check_busy, check_cp, check_live, check_rd, check_sign, run,
};
use crate::framework::{Monotone, Rng, analyze};

#[derive(Default)]
struct Stats {
    evals: [usize; 3],
    programs: usize,
    points_checked: usize,
}

/// Runs the randomized battery on 1,500 random CFGs drawn from `rng` and returns its part of the report.
pub fn battery(rng: &mut Rng) -> String {
    let names = [
        "reaching-defs",
        "liveness",
        "available-exprs",
        "very-busy-exprs",
        "const-prop",
        "sign",
    ];
    let mut stats: Vec<Stats> = names.iter().map(|_| Stats::default()).collect();
    let (mut buggy_caught, mut unsound_live_checked) = (0, 0);
    let mut total_steps = 0usize;
    const PROGRAMS: usize = 1500;
    for _ in 0..PROGRAMS {
        let cfg = random_cfg(rng);
        let traces: Vec<Trace> = (0..3)
            .map(|_| {
                let inputs: Vec<i64> = (0..6).map(|_| rng.range(-4, 4)).collect();
                run(&cfg, &inputs, 300)
            })
            .collect();
        total_steps += traces.iter().map(|t| t.steps.len()).sum::<usize>();

        let rd = ReachingDefs::new(&cfg);
        let live = Liveness {
            ignore_term_uses: false,
        };
        let ae = AvailExprs(ExprInfo::new(&cfg));
        let vb = VeryBusy(ExprInfo::new(&cfg));
        for a in [&rd as &dyn Monotone, &live, &ae, &vb, &ConstProp, &Sign] {
            a.monotone(&cfg, rng);
        }
        let mut record = |i: usize, evals: [usize; 3], pts: usize| {
            let s = &mut stats[i];
            for (sum, e) in s.evals.iter_mut().zip(evals) {
                *sum += e;
            }
            s.programs += 1;
            s.points_checked += pts;
        };
        let (pf, ev) = analyze(&rd, &cfg);
        assert!(
            traces.iter().all(|t| check_rd(&rd, &pf, t, &cfg)),
            "reaching defs unsound"
        );
        record(0, ev, 0);
        let (pf, ev) = analyze(&live, &cfg);
        assert!(
            traces.iter().all(|t| check_live(&pf, t, &cfg)),
            "liveness unsound"
        );
        record(1, ev, 0);
        // failure injection: the buggy liveness must be flagged whenever some branch variable is only read by the branch
        let bug = Liveness {
            ignore_term_uses: true,
        };
        let (bpf, _) = analyze(&bug, &cfg);
        unsound_live_checked += 1;
        if !traces.iter().all(|t| check_live(&bpf, t, &cfg)) {
            buggy_caught += 1;
        }
        let (pf, ev) = analyze(&ae, &cfg);
        assert!(
            traces.iter().all(|t| check_avail(&ae.0, &pf, t, &cfg)),
            "available exprs unsound"
        );
        record(2, ev, 0);
        let (pf, ev) = analyze(&vb, &cfg);
        assert!(
            traces.iter().all(|t| check_busy(&vb.0, &pf, t, &cfg)),
            "very busy exprs unsound"
        );
        record(3, ev, 0);
        let (pf, ev) = analyze(&ConstProp, &cfg);
        assert!(
            traces.iter().all(|t| check_cp(&pf, t)),
            "constant propagation unsound"
        );
        record(4, ev, 0);
        let (pf, ev) = analyze(&Sign, &cfg);
        assert!(
            traces.iter().all(|t| check_sign(&pf, t)),
            "sign analysis unsound"
        );
        record(5, ev, 0);
    }
    assert!(
        buggy_caught > 50,
        "failure injection: the checker should catch the buggy liveness often, caught {buggy_caught}"
    );
    let mut out = String::new();
    writeln!(
        out,
        "\n== {PROGRAMS} random CFGs, {total_steps} concrete steps checked: all six analyses sound, fixpoints, monotone, order-independent =="
    )
    .unwrap();
    writeln!(
        out,
        "failure injection: buggy liveness (ignores `br x` reads) caught on {buggy_caught}/{unsound_live_checked} programs"
    )
    .unwrap();
    writeln!(
        out,
        "\naverage transfer evaluations per program (lower is better):"
    )
    .unwrap();
    writeln!(
        out,
        "  {:<17} {:>8} {:>8} {:>8}",
        "analysis", "FIFO", "LIFO", "RPO-pq"
    )
    .unwrap();
    for (i, n) in names.iter().enumerate() {
        let s = &stats[i];
        let avg = |k: usize| s.evals[k] as f64 / s.programs as f64;
        writeln!(
            out,
            "  {:<17} {:>8.2} {:>8.2} {:>8.2}",
            n,
            avg(0),
            avg(1),
            avg(2)
        )
        .unwrap();
    }
    out
}

/// The order matters at scale: evaluations by worklist order on ladder CFGs of 40, 160 and 640 blocks.
pub fn ladders() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "\nladder CFGs (nested back edges): evaluations by worklist order"
    )
    .unwrap();
    writeln!(
        out,
        "  {:>5}  {:<15} {:>8} {:>8} {:>8}",
        "n", "analysis", "FIFO", "LIFO", "RPO-pq"
    )
    .unwrap();
    for n in [40usize, 160, 640] {
        let cfg = ladder(n);
        let (_, e) = analyze(
            &Liveness {
                ignore_term_uses: false,
            },
            &cfg,
        );
        writeln!(
            out,
            "  {:>5}  {:<15} {:>8} {:>8} {:>8}",
            n, "liveness", e[0], e[1], e[2]
        )
        .unwrap();
        let (_, e) = analyze(&ConstProp, &cfg);
        writeln!(
            out,
            "  {:>5}  {:<15} {:>8} {:>8} {:>8}",
            n, "const-prop", e[0], e[1], e[2]
        )
        .unwrap();
        // the mirror-image order is the right one for the opposite direction: a fixed order cannot win both
        assert!(e[2] <= e[0] * 2);
    }
    out
}
