//! The data model every stage shares: records and the messages on a channel, the mergeable aggregate, window kinds and
//! how a record is assigned to them, triggers and accumulation modes, what an operator emits, and the `Operator` trait.

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rec {
    pub(crate) id: u32,
    pub(crate) stream: u8, // 0 or 1; only the join looks at it
    pub(crate) key: u32,
    pub(crate) ts: i64,
    pub(crate) val: i64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum Msg {
    Record(Rec),
    Watermark(i64),
    Barrier(u64),
}
/// A mergeable aggregate (needed for session merges and for adding discarding-mode deltas).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Agg {
    pub(crate) count: u64,
    pub(crate) sum: i64,
    min: i64,
    max: i64,
}
impl Agg {
    pub(crate) const EMPTY: Agg = Agg {
        count: 0,
        sum: 0,
        min: i64::MAX,
        max: i64::MIN,
    };
    pub(crate) fn add(&mut self, v: i64) {
        self.merge(&Agg {
            count: 1,
            sum: v,
            min: v,
            max: v,
        });
    }
    pub(crate) fn merge(&mut self, o: &Agg) {
        self.count += o.count;
        self.sum += o.sum;
        self.min = self.min.min(o.min);
        self.max = self.max.max(o.max);
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Tumbling { size: i64 },
    Sliding { size: i64, slide: i64 },
    Session { gap: i64 },
}
impl Kind {
    /// The windows a record is assigned to (for sessions: its not-yet-merged proto-window).
    pub(crate) fn assign(&self, ts: i64) -> Vec<(i64, i64)> {
        match *self {
            Kind::Tumbling { size } => {
                let s = ts - ts.rem_euclid(size);
                vec![(s, s + size)]
            }
            Kind::Sliding { size, slide } => {
                let mut s = ts - ts.rem_euclid(slide); // latest window start <= ts
                let mut out = vec![];
                while s + size > ts {
                    out.push((s, s + size));
                    s -= slide;
                }
                out
            }
            Kind::Session { gap } => vec![(ts, ts + gap)],
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Trigger {
    OnWatermark,
    EarlyEvery(u64),
    PerRecord,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Accumulation {
    Accumulating,
    Discarding,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Timing {
    Early,
    OnTime,
    Late,
}
pub(crate) type WinKey = (u32, i64, i64); // (key, start, end)
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Out {
    Pane {
        win: WinKey,
        agg: Agg,
        timing: Timing,
        mode: Accumulation,
        fired_at: i64,
    },
    Retract {
        win: WinKey,
    },
    LateRecord {
        id: u32,
    },
    Joined {
        a: u32,
        b: u32,
    },
}
/// Allowed lateness test, used by the operators. `saturating_add` because the final watermark is i64::MAX.
pub(crate) fn expired(end: i64, lateness: i64, w: i64) -> bool {
    (end - 1).saturating_add(lateness) <= w
}

/// An operator is deterministic state + two callbacks. `Clone` IS the snapshot: nothing outside the value may influence its behaviour.
pub(crate) trait Operator: Clone {
    fn on_record(&mut self, r: Rec, w: i64, out: &mut Vec<Out>);
    fn on_watermark(&mut self, w: i64, out: &mut Vec<Out>);
    fn state_size(&self) -> usize;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sliding_record_lands_in_size_over_slide_windows() {
        let k = Kind::Sliding { size: 10, slide: 5 };
        assert_eq!(k.assign(7), vec![(5, 15), (0, 10)]);
        assert_eq!(k.assign(-3), vec![(-5, 5), (-10, 0)]);
    }

    #[test]
    fn merging_the_empty_aggregate_changes_nothing() {
        let mut a = Agg::EMPTY;
        a.add(4);
        a.add(-2);
        let before = a;
        a.merge(&Agg::EMPTY);
        assert_eq!(a, before);
        assert_eq!((a.count, a.sum, a.min, a.max), (2, 2, -2, 4));
    }

    #[test]
    fn lateness_is_measured_from_the_last_instant_of_the_window() {
        // window [0, 10), allowed lateness 5: state lives until the watermark reaches 9 + 5
        assert!(!expired(10, 5, 13));
        assert!(expired(10, 5, 14));
        // the final watermark is i64::MAX; the sum must not overflow
        assert!(expired(10, i64::MAX, i64::MAX));
    }
}
