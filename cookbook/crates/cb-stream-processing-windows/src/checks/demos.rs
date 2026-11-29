//! The demonstrations: event time against processing time, the watermark's latency against completeness, and
//! backpressure as the channel capacity grows. Each asserts the trend it prints.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::checks::generate::gen_log;
use crate::checks::oracle::batch_windows;
use crate::model::{Accumulation, Kind, Msg, Out, Timing, Trigger};
use crate::runtime::{Config, Mode, Rng, Runtime};
use crate::window::WindowOp;

pub fn event_vs_processing_time() -> String {
    let mut report = String::new();
    let mut rng = Rng::new(7);
    let log = gen_log(&mut rng, 3, 200, 1, 8, None);
    let cfg = Config {
        ops: 1,
        bound: 8,
        capacity: 8,
        mode: Mode::ExactlyOnce,
        checkpoint_every: 20,
        crash_every: 0,
        max_crashes: 0,
        op_speed: 4,
    };
    let kind = Kind::Tumbling { size: 100 };
    let mut by_event = vec![];
    let mut by_arrival = vec![];
    for schedule in [1u64, 2] {
        let mut rt = Runtime::new(
            cfg,
            &log,
            WindowOp::new(kind, 0, Trigger::OnWatermark, Accumulation::Accumulating),
        );
        rt.run(&mut Rng::new(schedule));
        by_event.push(rt.sink.table.clone());
        // "processing-time windows": every 100 consumed records form one bucket
        let arrivals: Vec<i64> = rt.traces[0]
            .iter()
            .filter_map(|&(_, m)| {
                if let Msg::Record(r) = m {
                    Some(r.val)
                } else {
                    None
                }
            })
            .collect();
        by_arrival.push(
            arrivals
                .chunks(100)
                .map(|c| c.iter().sum::<i64>())
                .collect::<Vec<_>>(),
        );
    }
    writeln!(report, "\nsame input, two schedules:").unwrap();
    writeln!(report,
        "  processing-time buckets of 100 arrivals, sums: {:?}\n                                          vs  {:?}",
        by_arrival[0], by_arrival[1]
    ).unwrap();
    writeln!(
        report,
        "  event-time tumbling windows: {} windows, identical in both: {}",
        by_event[0].len(),
        by_event[0] == by_event[1]
    )
    .unwrap();
    assert!(by_event[0] == by_event[1] && by_arrival[0] != by_arrival[1]);
    report
}
pub fn latency_completeness() -> String {
    let mut report = String::new();
    writeln!(report,
        "\nthe watermark trade-off: one input (disorder up to 40), one schedule, allowed lateness 0, tumbling 20"
    ).unwrap();
    writeln!(report,
        "  delay = how far in EVENT time the slowest partition had got past the window end when the operator fired the on-time pane"
    ).unwrap();
    writeln!(
        report,
        "  {:>4} {:>16} {:>14} {:>22}",
        "B", "records dropped", "on-time panes", "mean delay (event time)"
    )
    .unwrap();
    let mut rng = Rng::new(11);
    let log = gen_log(&mut rng, 3, 600, 4, 40, None);
    let (mut last_drop, mut last_delay) = (u64::MAX, f64::MIN);
    for bound in [0i64, 5, 15, 25, 40] {
        let cfg = Config {
            ops: 2,
            bound,
            capacity: 4,
            mode: Mode::ExactlyOnce,
            checkpoint_every: 25,
            crash_every: 0,
            max_crashes: 0,
            op_speed: 6,
        };
        let mut rt = Runtime::new(
            cfg,
            &log,
            WindowOp::new(
                Kind::Tumbling { size: 20 },
                0,
                Trigger::OnWatermark,
                Accumulation::Accumulating,
            ),
        );
        // the seed fixes the schedule whatever B is (B changes watermark values, not which messages exist)
        rt.run(&mut Rng::new(99));
        // fired_at = (newest ts the slowest channel had announced) - B - 1; panes flushed by the end-of-input watermark are left out
        let (mut delay, mut n) = (0i64, 0u64);
        for p in &rt.sink.panes {
            if let Out::Pane {
                win,
                timing: Timing::OnTime,
                fired_at,
                ..
            } = p
                && *fired_at != i64::MAX
            {
                delay += fired_at + bound + 1 - win.2; // fired_at = (max ts of the slowest partition) - B - 1
                n += 1;
            }
        }
        let dropped: u64 = rt.ops.iter().map(|o| o.op.dropped_pairs).sum();
        let mean = delay as f64 / n as f64;
        writeln!(report, "  {bound:>4} {dropped:>16} {n:>14} {mean:>22.1}").unwrap();
        assert!(
            dropped <= last_drop && mean >= last_delay,
            "a larger B can only drop less and fire later"
        );
        (last_drop, last_delay) = (dropped, mean);
    }
    assert_eq!(last_drop, 0, "B >= disorder drops nothing");
    report
}
pub fn backpressure() -> String {
    let mut report = String::new();
    writeln!(
        report,
        "\nbackpressure: slow operators (scheduling weight 1 against 4 for sources), checkpoints on"
    )
    .unwrap();
    writeln!(
        report,
        "  {:>8} {:>14} {:>14} {:>12}",
        "capacity", "deepest queue", "source stalls", "stalls/rec"
    )
    .unwrap();
    let mut rng = Rng::new(23);
    let log = gen_log(&mut rng, 4, 800, 8, 5, None);
    let records: u64 = log.iter().map(|p| p.len() as u64).sum();
    let mut prev = u64::MAX;
    for capacity in [2usize, 8, 32, 128, 100_000] {
        let cfg = Config {
            ops: 2,
            bound: 5,
            capacity,
            mode: Mode::ExactlyOnce,
            checkpoint_every: 50,
            crash_every: 0,
            max_crashes: 0,
            op_speed: 1,
        };
        let mut rt = Runtime::new(
            cfg,
            &log,
            WindowOp::new(
                Kind::Tumbling { size: 50 },
                0,
                Trigger::OnWatermark,
                Accumulation::Accumulating,
            ),
        );
        rt.run(&mut Rng::new(5));
        assert!(
            rt.stats.max_depth <= capacity,
            "the bound is never exceeded"
        );
        assert!(
            rt.sink.table == batch_windows(&log, Kind::Tumbling { size: 50 }, &BTreeSet::new()),
            "buffer size changes timing, never results"
        );
        writeln!(
            report,
            "  {capacity:>8} {:>14} {:>14} {:>12.2}",
            rt.stats.max_depth,
            rt.stats.source_stalls,
            rt.stats.source_stalls as f64 / records as f64
        )
        .unwrap();
        assert!(rt.stats.source_stalls <= prev);
        prev = rt.stats.source_stalls;
    }
    assert_eq!(
        prev, 0,
        "an effectively unbounded buffer never stalls (it just grows)"
    );
    report
}
