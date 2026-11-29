//! Hand-written cases: the window assigners, a session merge that retracts two panes, the idempotent commit, and the
//! window parameters the operator refuses.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::checks::oracle::batch_windows;
use crate::model::{Accumulation, Kind, Operator, Out, Rec, Trigger, WinKey};
use crate::sink::Sink;
use crate::window::WindowOp;

pub fn assigners_and_session_retraction() -> String {
    let mut report = String::new();
    let sliding = Kind::Sliding { size: 10, slide: 4 };
    assert_eq!(sliding.assign(9), vec![(8, 18), (4, 14), (0, 10)]);
    assert_eq!(
        Kind::Tumbling { size: 10 }.assign(-1),
        vec![(-10, 0)],
        "euclidean alignment below zero"
    );
    for ts in -50..50 {
        let brute: Vec<(i64, i64)> = (-25..25)
            .rev()
            .map(|i| (i * 4, i * 4 + 10))
            .filter(|w| w.0 <= ts && ts < w.1)
            .collect();
        assert_eq!(sliding.assign(ts), brute);
    }
    // two sessions that emitted early panes are bridged by a third record: both are retracted and one replaces them
    let mut op = WindowOp::new(
        Kind::Session { gap: 5 },
        0,
        Trigger::PerRecord,
        Accumulation::Accumulating,
    );
    let mut out = vec![];
    for (id, ts) in [(1, 0), (2, 8), (3, 4)] {
        op.on_record(
            Rec {
                id,
                stream: 0,
                key: 1,
                ts,
                val: 1,
            },
            i64::MIN,
            &mut out,
        );
    }
    let retracted: Vec<WinKey> = out
        .iter()
        .filter_map(|o| {
            if let Out::Retract { win } = o {
                Some(*win)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(retracted, vec![(1, 0, 5), (1, 8, 13)]);
    let mut sink = Sink::default();
    assert!(sink.commit(1, &out) && !sink.commit(1, &out));
    assert_eq!(
        sink.table.keys().copied().collect::<Vec<_>>(),
        vec![(1, 0, 13)]
    );
    assert_eq!(sink.table[&(1, 0, 13)].count, 3);
    // touching sessions stay apart (ts difference == gap)
    assert_eq!(
        batch_windows(
            &[vec![
                Rec {
                    id: 1,
                    stream: 0,
                    key: 1,
                    ts: 0,
                    val: 1
                },
                Rec {
                    id: 2,
                    stream: 0,
                    key: 1,
                    ts: 5,
                    val: 1
                }
            ]],
            Kind::Session { gap: 5 },
            &BTreeSet::new()
        )
        .len(),
        2
    );
    // parameters that would silently misbehave are refused at construction
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let refused = [
        (Kind::Tumbling { size: -10 }, 0),
        (Kind::Sliding { size: 2, slide: 10 }, 0),
        (
            Kind::Sliding {
                size: 10,
                slide: -1,
            },
            0,
        ),
        (Kind::Session { gap: 0 }, 0),
        (Kind::Tumbling { size: 10 }, -1),
    ]
    .map(|(kind, lateness)| {
        std::panic::catch_unwind(|| {
            WindowOp::new(
                kind,
                lateness,
                Trigger::OnWatermark,
                Accumulation::Accumulating,
            );
        })
        .is_err()
    });
    std::panic::set_hook(hook);
    assert_eq!(refused, [true; 5]);
    writeln!(
        report,
        "window assigners, session merge with retraction, idempotent commit: ok"
    )
    .unwrap();
    report
}
