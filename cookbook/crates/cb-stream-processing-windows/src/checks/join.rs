//! The interval join on 1000 random two-stream runs, with crashes, against a nested loop over the accepted records.

use std::fmt::Write as _;

use crate::checks::generate::{gen_log, scenario};
use crate::checks::oracle::{check_effective_history, sorted, walk_trace};
use crate::join::JoinOp;
use crate::model::Rec;
use crate::runtime::{Rng, Runtime};

pub fn interval_join() -> String {
    let mut report = String::new();
    let (mut pairs_total, mut late_total, mut crashes, mut max_state) =
        (0usize, 0usize, 0u32, 0usize);
    for seed in 0..1000u64 {
        let mut rng = Rng::new(seed + 130_000);
        let in_bounds = seed % 2 == 0;
        let mut sc = scenario(&mut rng, in_bounds);
        sc.lateness = 0; // the join has no allowed lateness, so regenerate the log for a bound of B alone
        let partitions = sc.log.len();
        sc.log = gen_log(
            &mut rng,
            partitions,
            60,
            3,
            sc.cfg.bound,
            if in_bounds { None } else { Some(40) },
        );
        let lo = rng.range(-15, 10);
        let hi = lo + rng.range(0, 20);
        let mut rt = Runtime::new(sc.cfg, &sc.log, JoinOp::new(lo, hi));
        rt.run(&mut Rng::new(seed));
        check_effective_history(&rt);
        let mut dropped = vec![];
        for t in &rt.traces {
            walk_trace(t, partitions, |_, r, w| {
                if w >= r.ts {
                    dropped.push(r.id);
                }
            });
        }
        dropped.sort();
        assert_eq!(
            sorted(&rt.sink.late),
            dropped,
            "seed {seed}: join late side output"
        );
        assert!(!in_bounds || dropped.is_empty());
        let all: Vec<Rec> = sc
            .log
            .iter()
            .flatten()
            .copied()
            .filter(|r| dropped.binary_search(&r.id).is_err())
            .collect();
        let mut want = vec![];
        for a in all.iter().filter(|r| r.stream == 0) {
            for b in all.iter().filter(|r| r.stream == 1) {
                if a.key == b.key && (lo..=hi).contains(&(b.ts - a.ts)) {
                    want.push((a.id, b.id));
                }
            }
        }
        want.sort();
        assert_eq!(
            sorted(&rt.sink.joined),
            want,
            "seed {seed}: join [{lo},{hi}] != nested loop"
        );
        pairs_total += want.len();
        late_total += dropped.len();
        crashes += rt.stats.crashes;
        max_state = max_state.max(rt.stats.max_state);
    }
    writeln!(report,
        "\ninterval join, 1000 random two-stream runs (half in bounds) == nested loop over accepted records"
    ).unwrap();
    writeln!(report,
        "  pairs {pairs_total}, late records {late_total}, crashes {crashes}, largest per-operator join buffer {max_state}"
    ).unwrap();
    assert!(pairs_total > 5000 && late_total > 500 && crashes > 500);
    report
}
