//! The random runs: 1000 streams within B + L must equal batch exactly, 1000 streams beyond it must lose exactly what
//! the trace oracle predicts, and the mutation check shows that the two broken protocols are caught.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::checks::generate::{max_disorder, run_windows, scenario};
use crate::checks::oracle::{
    batch_windows, check_effective_history, expected_drops, sorted, totals_per_key,
};
use crate::model::{Accumulation, Kind, Operator, Out, Timing, Trigger};
use crate::runtime::{Mode, Rng, Runtime, Stats};
use crate::sink::Sink;

/// Per window: at most one on-time pane per lifetime, and under the plain watermark trigger no early panes at all.
fn check_panes(sink: &Sink, trigger: Trigger, session: bool) {
    let mut on_time = BTreeSet::new();
    for p in &sink.panes {
        if let Out::Pane {
            win,
            timing,
            fired_at,
            ..
        } = p
        {
            match timing {
                Timing::Early => assert!(
                    trigger != Trigger::OnWatermark && *fired_at < win.2 - 1,
                    "early pane after completion"
                ),
                Timing::OnTime => assert!(
                    on_time.insert(*win) && *fired_at >= win.2 - 1,
                    "second or premature on-time pane for {win:?}"
                ),
                Timing::Late => assert!(
                    on_time.contains(win) || session,
                    "late pane without an on-time pane"
                ),
            }
        }
    }
}
#[derive(Default)]
struct Totals {
    records: u64,
    windows: u64,
    panes: [u64; 3],
    late_side: u64,
    dropped_pairs: u64,
    stats: Stats,
    by_kind: [u64; 3],
}
impl Totals {
    fn absorb<O: Operator>(&mut self, rt: &Runtime<O>) {
        self.records += rt.log.iter().map(|p| p.len() as u64).sum::<u64>();
        self.windows += rt.sink.table.len() as u64;
        for p in &rt.sink.panes {
            if let Out::Pane { timing, .. } = p {
                self.panes[*timing as usize] += 1;
            }
        }
        self.late_side += rt.sink.late.len() as u64;
        let (a, b) = (&mut self.stats, &rt.stats);
        a.delivered += b.delivered;
        a.checkpoints += b.checkpoints;
        a.crashes += b.crashes;
        a.crashes_mid_checkpoint += b.crashes_mid_checkpoint;
        a.crashes_before_commit += b.crashes_before_commit;
        a.duplicate_commits_ignored += b.duplicate_commits_ignored;
        a.source_stalls += b.source_stalls;
        a.max_depth = a.max_depth.max(b.max_depth);
        a.max_state = a.max_state.max(b.max_state);
    }
    fn print(&self, report: &mut String) {
        writeln!(report,
            "  input records {}, final windows {}, committed panes early/on-time/late {}/{}/{}, late side output {}, dropped (record, window) pairs {}",
            self.records,
            self.windows,
            self.panes[0],
            self.panes[1],
            self.panes[2],
            self.late_side,
            self.dropped_pairs
        ).unwrap();
        let s = &self.stats;
        writeln!(report,
            "  runs by window kind tumbling/sliding/session {:?}; checkpoints {}, crashes {} (mid-checkpoint {}, durable-but-uncommitted {}), repeat commits ignored {}",
            self.by_kind,
            s.checkpoints,
            s.crashes,
            s.crashes_mid_checkpoint,
            s.crashes_before_commit,
            s.duplicate_commits_ignored
        ).unwrap();
        writeln!(report,
            "  records processed {} for {} inputs ({:.2}x: the replays), deepest channel {}, source stalls {}",
            s.delivered,
            self.records,
            s.delivered as f64 / self.records as f64,
            s.max_depth,
            s.source_stalls
        ).unwrap();
    }
}
fn kind_index(k: Kind) -> usize {
    match k {
        Kind::Tumbling { .. } => 0,
        Kind::Sliding { .. } => 1,
        Kind::Session { .. } => 2,
    }
}
pub fn in_bounds() -> String {
    let mut report = String::new();
    let mut t = Totals::default();
    for seed in 0..1000u64 {
        let sc = scenario(&mut Rng::new(seed), true);
        assert!(max_disorder(&sc.log) <= sc.cfg.bound + sc.lateness);
        let rt = run_windows(&sc, seed ^ 0xABCD);
        let want = batch_windows(&sc.log, sc.kind, &BTreeSet::new());
        assert!(
            rt.sink.table == want,
            "seed {seed} {:?} {:?} {:?}: streaming != batch\n got {:?}\nwant {:?}",
            sc.kind,
            sc.trigger,
            sc.accumulation,
            rt.sink.table,
            want
        );
        assert!(
            rt.sink.late.is_empty() && rt.ops.iter().all(|o| o.op.dropped_pairs == 0),
            "seed {seed}: nothing may be dropped within B + L"
        );
        check_effective_history(&rt);
        check_panes(
            &rt.sink,
            sc.trigger,
            matches!(sc.kind, Kind::Session { .. }),
        );
        t.by_kind[kind_index(sc.kind)] += 1;
        t.absorb(&rt);
    }
    writeln!(report,
        "1000 random streams with disorder <= B + L, with crashes: committed windows == batch GROUP BY, nothing dropped"
    ).unwrap();
    t.print(&mut report);
    let s = &t.stats;
    assert!(
        s.crashes > 1000
            && s.crashes_mid_checkpoint > 100
            && s.crashes_before_commit > 50
            && s.duplicate_commits_ignored > 500,
        "the failure cases must really occur"
    );
    assert!(t.panes.iter().all(|&n| n > 100) && t.by_kind.iter().all(|&n| n > 200));
    report
}
pub fn out_of_bounds() -> String {
    let mut report = String::new();
    let mut t = Totals::default();
    let mut runs_with_drops = 0;
    for seed in 0..1000u64 {
        let sc = scenario(&mut Rng::new(seed + 50_000), false);
        let rt = run_windows(&sc, seed ^ 0x1234);
        check_effective_history(&rt);
        let session = matches!(sc.kind, Kind::Session { .. });
        check_panes(&rt.sink, sc.trigger, session);
        let engine_dropped: u64 = rt.ops.iter().map(|o| o.op.dropped_pairs).sum();
        let late = sorted(&rt.sink.late);
        if session {
            // conservation: each record is in exactly one final session or in the side output
            assert_eq!(engine_dropped, late.len() as u64);
            let mut want = totals_per_key(&batch_windows(&sc.log, sc.kind, &BTreeSet::new()));
            for r in sc
                .log
                .iter()
                .flatten()
                .filter(|r| late.binary_search(&r.id).is_ok())
            {
                let e = want.get_mut(&r.key).unwrap();
                e.0 -= 1;
                e.1 -= r.val;
            }
            want.retain(|_, v| v.0 > 0);
            assert!(
                totals_per_key(&rt.sink.table) == want,
                "seed {seed}: session conservation"
            );
        } else {
            let (pairs, side) = expected_drops(&rt, sc.kind, sc.lateness);
            assert_eq!(
                engine_dropped,
                pairs.len() as u64,
                "seed {seed}: late-dropped pair count"
            );
            assert_eq!(late, side, "seed {seed}: late side output");
            assert!(
                rt.sink.table == batch_windows(&sc.log, sc.kind, &pairs),
                "seed {seed} {:?}: streaming != batch minus the dropped pairs",
                sc.kind
            );
        }
        runs_with_drops += (engine_dropped > 0) as u32;
        t.dropped_pairs += engine_dropped;
        t.by_kind[kind_index(sc.kind)] += 1;
        t.absorb(&rt);
    }
    writeln!(report,
        "\n1000 random streams with stragglers beyond B + L ({runs_with_drops} of them lost data): drops and side output match the trace oracle"
    ).unwrap();
    writeln!(report,
        "  (tumbling/sliding: results == batch minus exactly those pairs; sessions: count and sum conservation only)"
    ).unwrap();
    t.print(&mut report);
    assert!(
        runs_with_drops > 600 && t.dropped_pairs > 3000 && t.late_side > 1000 && t.panes[2] > 100
    );
    report
}
/// The checks above are only worth something if broken protocols fail them.
pub fn mutations() -> String {
    let mut report = String::new();
    writeln!(report,
        "\nmutation check, 600 in-bounds tumbling runs each (discarding panes, so every duplicate effect is visible):"
    ).unwrap();
    writeln!(
        report,
        "  {:<14} {:>11} {:>17} {:>18}",
        "protocol", "runs wrong", "extra count", "missing count"
    )
    .unwrap();
    for mode in [Mode::ExactlyOnce, Mode::NoAlignment, Mode::ImmediateSink] {
        let (mut wrong, mut extra, mut missing) = (0, 0u64, 0u64);
        for seed in 0..600u64 {
            let mut sc = scenario(&mut Rng::new(seed + 90_000), true);
            sc.kind = Kind::Tumbling { size: 10 };
            sc.accumulation = Accumulation::Discarding;
            sc.cfg.mode = mode;
            let rt = run_windows(&sc, seed);
            let want = batch_windows(&sc.log, sc.kind, &BTreeSet::new());
            wrong += (rt.sink.table != want) as u32;
            let (got, want) = (totals_per_key(&rt.sink.table), totals_per_key(&want));
            for (k, w) in &want {
                let g = got.get(k).map_or(0, |g| g.0);
                extra += g.saturating_sub(w.0);
                missing += w.0.saturating_sub(g);
            }
        }
        writeln!(
            report,
            "  {:<14} {wrong:>11} {extra:>17} {missing:>18}",
            format!("{mode:?}")
        )
        .unwrap();
        match mode {
            Mode::ExactlyOnce => assert!(wrong == 0 && extra == 0 && missing == 0),
            // At-least-once. Records that overtake a barrier are counted in the snapshot AND replayed. A replayed copy may even look late (its channel
            // watermark was snapshotted ahead of the rewound source), but then the original is already counted. Records not in the snapshot are still
            // within B + L of every watermark in it, so nothing can go missing.
            Mode::NoAlignment => assert!(
                wrong > 30 && extra > 100 && missing == 0,
                "skipping alignment must be detected, as over-counting"
            ),
            Mode::ImmediateSink => assert!(
                wrong > 300 && extra > 1000 && missing == 0,
                "a non-transactional sink must be detected"
            ),
        }
    }
    report
}
