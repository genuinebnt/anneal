//! The keyed window operator: tumbling, sliding and session windows with allowed lateness, early and late panes,
//! accumulating or discarding output, and retractions when sessions merge.

use std::collections::BTreeMap;

use crate::model::{Accumulation, Agg, Kind, Operator, Out, Rec, Timing, Trigger, WinKey, expired};

#[derive(Clone, Debug)]
struct WinState {
    total: Agg,
    delta: Agg, // since the last pane
    on_time_done: bool,
}
#[derive(Clone)]
pub(crate) struct WindowOp {
    kind: Kind,
    lateness: i64,
    trigger: Trigger,
    mode: Accumulation,
    windows: BTreeMap<WinKey, WinState>, // keyed state
    pub(crate) dropped_pairs: u64,       // part of the snapshot, so replays do not count twice
}
impl WindowOp {
    pub(crate) fn new(kind: Kind, lateness: i64, trigger: Trigger, mode: Accumulation) -> Self {
        let sized = match kind {
            Kind::Tumbling { size } => size > 0,
            // a slide above the size leaves gaps: an on-time record in one would be reported as late
            Kind::Sliding { size, slide } => 0 < slide && slide <= size,
            Kind::Session { gap } => gap > 0,
        };
        assert!(
            sized && lateness >= 0,
            "bad window: {kind:?}, lateness {lateness}"
        );
        assert!(
            !(matches!(kind, Kind::Session { .. }) && mode == Accumulation::Discarding),
            "discarding sessions would need delta retractions"
        );
        WindowOp {
            kind,
            lateness,
            trigger,
            mode,
            windows: BTreeMap::new(),
            dropped_pairs: 0,
        }
    }
    fn emit(
        mode: Accumulation,
        win: WinKey,
        st: &mut WinState,
        timing: Timing,
        w: i64,
        out: &mut Vec<Out>,
    ) {
        let agg = match mode {
            Accumulation::Accumulating => st.total,
            Accumulation::Discarding => st.delta,
        };
        st.delta = Agg::EMPTY;
        out.push(Out::Pane {
            win,
            agg,
            timing,
            mode,
            fired_at: w,
        });
    }
    /// Put `val` into window `win` (already merged for sessions) and fire whatever the trigger asks for.
    fn update(&mut self, win: WinKey, mut st: WinState, val: i64, w: i64, out: &mut Vec<Out>) {
        st.total.add(val);
        st.delta.add(val);
        if w >= win.2 - 1 {
            // the watermark already passed the end: a late but allowed record refines the result at once
            let timing = if st.on_time_done {
                Timing::Late
            } else {
                Timing::OnTime
            };
            st.on_time_done = true;
            Self::emit(self.mode, win, &mut st, timing, w, out);
        } else {
            let early = match self.trigger {
                Trigger::OnWatermark => false,
                Trigger::EarlyEvery(n) => st.delta.count >= n,
                Trigger::PerRecord => true,
            };
            if early {
                Self::emit(self.mode, win, &mut st, Timing::Early, w, out);
            }
        }
        self.windows.insert(win, st);
    }
}
impl Operator for WindowOp {
    fn on_record(&mut self, r: Rec, w: i64, out: &mut Vec<Out>) {
        let fresh = WinState {
            total: Agg::EMPTY,
            delta: Agg::EMPTY,
            on_time_done: false,
        };
        let assigned = self.kind.assign(r.ts);
        let mut accepted = 0;
        for &(mut start, mut end) in &assigned {
            if let Kind::Session { .. } = self.kind {
                // merge with every LIVE session of this key that overlaps the proto-window
                let hits: Vec<WinKey> = self
                    .windows
                    .range((r.key, i64::MIN, i64::MIN)..=(r.key, i64::MAX, i64::MAX))
                    .map(|(k, _)| *k)
                    .filter(|k| k.1 < end && start < k.2)
                    .collect();
                let (ms, me) = hits
                    .iter()
                    .fold((start, end), |a, k| (a.0.min(k.1), a.1.max(k.2)));
                if expired(me, self.lateness, w) {
                    debug_assert!(hits.is_empty(), "a live session cannot be expired");
                    self.dropped_pairs += 1;
                    continue;
                }
                (start, end) = (ms, me);
                let mut merged = fresh.clone();
                for k in hits {
                    let old = self.windows.remove(&k).unwrap();
                    merged.total.merge(&old.total);
                    // accumulating mode: the new window's next pane carries the full total, so panes of vanished windows are retracted
                    merged.delta.merge(&old.delta);
                    if k == (r.key, start, end) {
                        merged.on_time_done = old.on_time_done;
                    } else if old.delta.count < old.total.count {
                        out.push(Out::Retract { win: k }); // at least one pane had been emitted for it
                    }
                }
                self.update((r.key, start, end), merged, r.val, w, out);
            } else {
                if expired(end, self.lateness, w) {
                    self.dropped_pairs += 1;
                    continue;
                }
                let win = (r.key, start, end);
                let st = self.windows.remove(&win).unwrap_or(fresh.clone());
                self.update(win, st, r.val, w, out);
            }
            accepted += 1;
        }
        if accepted == 0 {
            out.push(Out::LateRecord { id: r.id });
        }
    }
    fn on_watermark(&mut self, w: i64, out: &mut Vec<Out>) {
        let (mode, lateness) = (self.mode, self.lateness);
        self.windows.retain(|&win, st| {
            if w >= win.2 - 1 && !st.on_time_done {
                st.on_time_done = true;
                // always fire on completion, even if early panes already carried everything (that confirms the result as complete)
                Self::emit(mode, win, st, Timing::OnTime, w, out);
            }
            !expired(win.2, lateness, w) // state cleanup
        });
    }
    fn state_size(&self) -> usize {
        self.windows.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: u32, ts: i64) -> Rec {
        Rec {
            id,
            stream: 0,
            key: 7,
            ts,
            val: 1,
        }
    }

    fn tumbling(lateness: i64) -> WindowOp {
        WindowOp::new(
            Kind::Tumbling { size: 10 },
            lateness,
            Trigger::OnWatermark,
            Accumulation::Accumulating,
        )
    }

    #[test]
    fn the_watermark_fires_one_on_time_pane_and_purges_the_window() {
        let mut op = tumbling(0);
        let mut out = vec![];
        op.on_record(rec(1, 3), i64::MIN, &mut out);
        op.on_record(rec(2, 8), i64::MIN, &mut out);
        assert!(
            out.is_empty(),
            "the plain watermark trigger emits nothing early"
        );
        op.on_watermark(8, &mut out);
        assert!(out.is_empty(), "the window [0, 10) is complete only at 9");
        op.on_watermark(9, &mut out);
        assert!(matches!(
            out.as_slice(),
            [Out::Pane {
                win: (7, 0, 10),
                agg: Agg { count: 2, .. },
                timing: Timing::OnTime,
                ..
            }]
        ));
        assert_eq!(op.state_size(), 0, "no allowed lateness: purged at once");
    }

    #[test]
    fn a_record_within_the_allowed_lateness_refines_the_result() {
        let mut op = tumbling(5);
        let mut out = vec![];
        op.on_record(rec(1, 3), i64::MIN, &mut out);
        op.on_watermark(9, &mut out);
        op.on_record(rec(2, 4), 12, &mut out);
        assert!(matches!(
            out.as_slice(),
            [
                Out::Pane {
                    timing: Timing::OnTime,
                    agg: Agg { count: 1, .. },
                    ..
                },
                Out::Pane {
                    timing: Timing::Late,
                    agg: Agg { count: 2, .. },
                    ..
                },
            ]
        ));
        assert_eq!(op.dropped_pairs, 0);
    }

    #[test]
    fn a_record_past_the_allowed_lateness_goes_to_the_side_output() {
        let mut op = tumbling(5);
        let mut out = vec![];
        op.on_record(rec(9, 4), 14, &mut out);
        assert_eq!(out, vec![Out::LateRecord { id: 9 }]);
        assert_eq!(op.dropped_pairs, 1);
        assert_eq!(op.state_size(), 0);
    }
}
