//! Section 5 of the report: 2000 random programs. Every value a concrete run observes must lie inside the
//! analysis's abstraction, and every concrete error must happen at a site that raised an alarm.

use crate::analyzer::{An, analyze, make_config, precision};
use crate::checks::generate::{Rng, random_prog, run_concrete};
use crate::concrete::Conc;
use crate::domains::{Dom, Itv, Par, Prod, Sign};
use crate::lang::{Prog, all_checks};

/// Every observed value is inside the inferred abstraction and every concrete error happened at an alarmed site.
fn check_sound<D: Dom>(_p: &Prog, an: &An<D>, runs: &[Conc]) {
    for r in runs {
        for (s, v) in &r.obs {
            let a = an.vals.get(s).unwrap_or_else(|| {
                panic!(
                    "{}: site {s} executed but analysis thinks it is unreachable",
                    D::name()
                )
            });
            assert!(
                a.contains(*v),
                "{}: site {s} observed {v} outside {a:?}",
                D::name()
            );
        }
        for ev in &r.events {
            assert!(
                an.alarms.contains(ev),
                "{}: concrete error {ev:?} at a site the analysis proved safe",
                D::name()
            );
        }
    }
}

/// What section 5 prints: the counts of the soundness check and the checks each domain proved.
pub struct RandomReport {
    /// Programs generated.
    pub programs: usize,
    /// Values observed by the concrete runs, all inside the abstractions.
    pub observed: usize,
    /// Concrete run-time errors, all at alarmed sites.
    pub errors: usize,
    /// How often the fuse tripped when the analysis ran without widening.
    pub fuse_without_widening: usize,
    /// All checks of all programs, and by kind (overflow, division by zero, bounds).
    pub checks: usize,
    pub checks_by_kind: [usize; 3],
    /// Checks proven safe: interval (thresholds and narrowing), interval (plain widening), sign, parity, product.
    pub proven: [usize; 5],
    /// Checks proven safe by kind, for interval (thresholds and narrowing), sign, parity and product.
    pub proven_by_kind: [[usize; 3]; 4],
}

/// Section 5: soundness against concrete runs, termination with widening, and precision, on 2000 random programs.
pub fn random_programs(rng: &mut Rng) -> RandomReport {
    let configs: [(&str, bool, usize, bool); 2] = [
        ("thresholds+narrowing", true, 2, true),
        ("plain widening", false, 0, true),
    ];
    let mut safe = [[0usize; 2]; 6];
    let mut total = 0usize;
    let (mut obs_total, mut event_total, mut fuse_no_widen) = (0, 0, 0);
    let mut by_kind = [[0usize; 3]; 4]; // (domain) x (Ovf, Div, Oob) proven
    let mut kind_total = [0usize; 3];
    for _ in 0..2000 {
        let p = random_prog(rng);
        let runs: Vec<Conc> = (0..4).map(|_| run_concrete(&p, rng)).collect();
        obs_total += runs.iter().map(|r| r.obs.len()).sum::<usize>();
        event_total += runs.iter().map(|r| r.events.len()).sum::<usize>();
        let mut checks = vec![];
        all_checks(&p.stmts, &mut checks);
        total += checks.len();
        for (_, c) in &checks {
            kind_total[*c as usize] += 1;
        }
        for (ci, (_, th, nar, wid)) in configs.iter().enumerate() {
            let cfg = make_config(&p, *th, *nar, *wid);
            let (an, _) = analyze::<Itv>(&p, &cfg);
            assert_eq!(
                an.fuse_trips, 0,
                "widening must terminate without needing the fuse"
            );
            check_sound(&p, &an, &runs);
            safe[ci][0] += precision(&p, &an.alarms).0;
            if ci == 0 {
                for (s, c) in &checks {
                    if !an.alarms.contains(&(*s, *c)) {
                        by_kind[0][*c as usize] += 1;
                    }
                }
            }
        }
        let cfg = make_config(&p, true, 2, true);
        let (an, _) = analyze::<Sign>(&p, &cfg);
        assert_eq!(an.fuse_trips, 0);
        check_sound(&p, &an, &runs);
        safe[2][0] += precision(&p, &an.alarms).0;
        for (s, c) in &checks {
            if !an.alarms.contains(&(*s, *c)) {
                by_kind[1][*c as usize] += 1;
            }
        }
        let (an, _) = analyze::<Par>(&p, &cfg);
        assert_eq!(an.fuse_trips, 0);
        check_sound(&p, &an, &runs);
        safe[3][0] += precision(&p, &an.alarms).0;
        for (s, c) in &checks {
            if !an.alarms.contains(&(*s, *c)) {
                by_kind[2][*c as usize] += 1;
            }
        }
        let (an, _) = analyze::<Prod>(&p, &cfg);
        assert_eq!(an.fuse_trips, 0);
        check_sound(&p, &an, &runs);
        safe[4][0] += precision(&p, &an.alarms).0;
        for (s, c) in &checks {
            if !an.alarms.contains(&(*s, *c)) {
                by_kind[3][*c as usize] += 1;
            }
        }
        // without widening, loops with large bounds do not converge: count how often the fuse trips (soundly)
        let (an, _) = analyze::<Itv>(&p, &make_config(&p, false, 0, false));
        fuse_no_widen += an.fuse_trips;
        check_sound(&p, &an, &runs);
    }
    // precision ordering that must hold by construction
    assert!(
        safe[0][0] >= safe[1][0],
        "narrowing and thresholds cannot lose checks"
    );
    assert!(
        safe[4][0] >= safe[0][0],
        "the reduced product is at least as precise as intervals"
    );
    assert!(safe[4][0] >= safe[3][0]);
    RandomReport {
        programs: 2000,
        observed: obs_total,
        errors: event_total,
        fuse_without_widening: fuse_no_widen,
        checks: total,
        checks_by_kind: kind_total,
        proven: [safe[0][0], safe[1][0], safe[2][0], safe[3][0], safe[4][0]],
        proven_by_kind: by_kind,
    }
}
